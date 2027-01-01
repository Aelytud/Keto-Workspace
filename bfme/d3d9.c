/*
 * d3d9.dll in front of DXVK (dxvk_d3d9.dll): forwards every call and repairs one bug of the games.
 *
 * When BFME turns a height map into a bump map it reads the pixel left of the first one, 4 bytes before the
 * locked texture (lotrbfme.exe 2.22 at 0xb9e8c8). DXVK's textures start on a page of their own, and when nothing
 * is mapped before that page the game crashes, at random, mostly while it loads. The value does not matter, so
 * this maps a page of zeros there and lets the read run again. The game files stay untouched, which matches
 * between players depend on.
 *
 * The games guard their data with a mutex and take it many thousand times in a busy second. Wine asks its server for
 * every step of that where the kernel has no ntsync (Talos), and the picture stands still for a second or more. A mutex
 * without a name is only used inside the game, so critical sections do the same without asking anybody.
 *
 * While the player aims an ability the games hide the pointer. Wine then locks the real one where it is, and when the
 * game shows its arrow at the edge of the picture it jumps back there, so the camera stops or runs the wrong way. So it
 * gets a pointer nobody can see instead of none, and the real one stays where the player moved it.
 *
 * It also counts the pictures the game shows, once a second into FRAMES, for the statistics (metrics.py).
 */
#define COBJMACROS
#include <d3d9.h>
#include <stdio.h>
#include <windows.h>

#define FRAMES "Z:\\dev\\shm\\keto-frames"

static LONG CALLBACK fill_hole(EXCEPTION_POINTERS *info)
{
    const EXCEPTION_RECORD *e = info->ExceptionRecord;
    MEMORY_BASIC_INFORMATION memory;
    ULONG_PTR address;

    if (e->ExceptionCode != EXCEPTION_ACCESS_VIOLATION || e->NumberParameters < 2 || e->ExceptionInformation[0] != 0)
        return EXCEPTION_CONTINUE_SEARCH;
    address = e->ExceptionInformation[1];
    /* Only the last 4 bytes of a page, and never near the null pointer: any other bad read is a real crash */
    if ((address & 0xfff) < 0xffc || address < 0x100000 || !VirtualQuery((void *)address, &memory, sizeof(memory)))
        return EXCEPTION_CONTINUE_SEARCH;
    if (memory.State == MEM_FREE &&
        VirtualAlloc((void *)(address & ~(ULONG_PTR)0xffff), 0x10000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE))
        return EXCEPTION_CONTINUE_EXECUTION;
    if (memory.State == MEM_RESERVE &&
        VirtualAlloc((void *)(address & ~(ULONG_PTR)0xfff), 0x1000, MEM_COMMIT, PAGE_READWRITE))
        return EXCEPTION_CONTINUE_EXECUTION;
    return EXCEPTION_CONTINUE_SEARCH;
}

static void count_frame(void)
{
    static LARGE_INTEGER frequency, last, written;
    static unsigned long long frames;
    static double longest;
    static unsigned long slow[3];                 /* pictures that took over 50, 100 and 250 ms */
    LARGE_INTEGER now;
    double ms;

    if (!frequency.QuadPart)
        QueryPerformanceFrequency(&frequency);
    QueryPerformanceCounter(&now);
    ms = last.QuadPart ? (now.QuadPart - last.QuadPart) * 1000.0 / frequency.QuadPart : 0;
    last = now;
    frames++;
    if (ms > longest)
        longest = ms;
    slow[0] += ms > 50;
    slow[1] += ms > 100;
    slow[2] += ms > 250;
    if (ms > 50 || now.QuadPart - written.QuadPart >= frequency.QuadPart) {
        char line[96];
        DWORD done;
        HANDLE file = CreateFileA(FRAMES, GENERIC_WRITE, FILE_SHARE_READ, NULL, CREATE_ALWAYS, 0, NULL);

        if (file != INVALID_HANDLE_VALUE) {
            WriteFile(file, line, snprintf(line, sizeof(line), "%llu %.1f %lu %lu %lu\n", frames, longest, slow[0],
                                          slow[1], slow[2]), &done, NULL);
            CloseHandle(file);
        }
        written = now;
        longest = 0;
    }
}

static HRESULT (WINAPI *create_device)(IDirect3D9 *, UINT, D3DDEVTYPE, HWND, DWORD, D3DPRESENT_PARAMETERS *,
                                       IDirect3DDevice9 **);
static HRESULT (WINAPI *present)(IDirect3DDevice9 *, const RECT *, const RECT *, HWND, const RGNDATA *);

static HRESULT WINAPI counted_present(IDirect3DDevice9 *device, const RECT *from, const RECT *to, HWND window,
                                      const RGNDATA *dirty)
{
    count_frame();
    return present(device, from, to, window, dirty);
}

/* Puts mine into a table of functions; all objects of a class share theirs, so once is enough. */
static void replace(void **slot, void *mine, void **original)
{
    DWORD old;

    if (*slot == mine || !VirtualProtect(slot, sizeof(*slot), PAGE_READWRITE, &old))
        return;
    *original = *slot;
    *slot = mine;
    VirtualProtect(slot, sizeof(*slot), old, &old);
}

static HRESULT WINAPI counted_create_device(IDirect3D9 *d3d, UINT adapter, D3DDEVTYPE type, HWND window, DWORD flags,
                                            D3DPRESENT_PARAMETERS *parameters, IDirect3DDevice9 **device)
{
    HRESULT result = create_device(d3d, adapter, type, window, flags, parameters, device);

    if (SUCCEEDED(result))
        replace((void **)&(*device)->lpVtbl->Present, (void *)counted_present, (void **)&present);
    return result;
}

IDirect3D9 *WINAPI Direct3DCreate9(UINT version)
{
    static IDirect3D9 *(WINAPI *create)(UINT);
    IDirect3D9 *d3d;

    if (!create)
        create = (void *)GetProcAddress(LoadLibraryA("dxvk_d3d9.dll"), "Direct3DCreate9");
    d3d = create ? create(version) : NULL;
    if (d3d)
        replace((void **)&d3d->lpVtbl->CreateDevice, (void *)counted_create_device, (void **)&create_device);
    return d3d;
}

/* The lock behind a mutex, by its handle; handles are small multiples of four */
static CRITICAL_SECTION *locks[1 << 14];

static CRITICAL_SECTION *lock_of(HANDLE handle)
{
    ULONG_PTR number = (ULONG_PTR)handle >> 2;

    return ((ULONG_PTR)handle & 3) == 0 && number < ARRAYSIZE(locks) ? locks[number] : NULL;
}

static HANDLE WINAPI fast_create(SECURITY_ATTRIBUTES *security, BOOL owned, const char *name)
{
    HANDLE handle = CreateMutexA(security, name ? owned : FALSE, name);
    ULONG_PTR number = (ULONG_PTR)handle >> 2;
    CRITICAL_SECTION *lock;

    if (name || !handle)
        return handle;
    if (number < ARRAYSIZE(locks) && (lock = HeapAlloc(GetProcessHeap(), 0, sizeof(*lock)))) {
        InitializeCriticalSection(lock);
        if (owned)
            EnterCriticalSection(lock);
        locks[number] = lock;
    } else if (owned) {
        WaitForSingleObject(handle, INFINITE);
    }
    SetLastError(ERROR_SUCCESS);
    return handle;
}

static DWORD WINAPI fast_wait(HANDLE handle, DWORD timeout)
{
    CRITICAL_SECTION *lock = lock_of(handle);
    DWORD start;

    if (!lock)
        return WaitForSingleObject(handle, timeout);
    if (timeout == INFINITE) {
        EnterCriticalSection(lock);
        return WAIT_OBJECT_0;
    }
    for (start = GetTickCount(); !TryEnterCriticalSection(lock); Sleep(1))
        if (GetTickCount() - start >= timeout)
            return WAIT_TIMEOUT;
    return WAIT_OBJECT_0;
}

/* The sound library waits for its mutex or the event that ends it, whichever comes first. */
static DWORD WINAPI fast_wait_any(DWORD count, const HANDLE *handles, BOOL all, DWORD timeout)
{
    HANDLE others[MAXIMUM_WAIT_OBJECTS];
    DWORD places[MAXIMUM_WAIT_OBJECTS], start = GetTickCount(), rest = 0, i, result;

    for (i = 0; i < count && i < MAXIMUM_WAIT_OBJECTS; i++)
        if (!lock_of(handles[i])) {
            others[rest] = handles[i];
            places[rest++] = i;
        }
    if (rest == count || all || count > MAXIMUM_WAIT_OBJECTS)
        return WaitForMultipleObjects(count, handles, all, timeout);
    for (;;) {
        for (i = 0; i < count; i++) {
            CRITICAL_SECTION *lock = lock_of(handles[i]);

            if (lock && TryEnterCriticalSection(lock))
                return WAIT_OBJECT_0 + i;
        }
        if (timeout != INFINITE && GetTickCount() - start >= timeout)
            return WAIT_TIMEOUT;
        if (!rest) {
            Sleep(1);
            continue;
        }
        result = WaitForMultipleObjects(rest, others, FALSE, 1);
        if (result < WAIT_OBJECT_0 + rest)
            return WAIT_OBJECT_0 + places[result - WAIT_OBJECT_0];
        if (result != WAIT_TIMEOUT)
            return result;
    }
}

static BOOL WINAPI fast_release(HANDLE handle)
{
    CRITICAL_SECTION *lock = lock_of(handle);

    if (!lock)
        return ReleaseMutex(handle);
    if (lock->OwningThread != ULongToHandle(GetCurrentThreadId())) {
        SetLastError(ERROR_NOT_OWNER);
        return FALSE;
    }
    LeaveCriticalSection(lock);
    return TRUE;
}

static BOOL WINAPI fast_close(HANDLE handle)
{
    CRITICAL_SECTION *lock = lock_of(handle);

    if (lock) {                                   /* the number is free for another object once it is closed */
        locks[(ULONG_PTR)handle >> 2] = NULL;
        DeleteCriticalSection(lock);
        HeapFree(GetProcessHeap(), 0, lock);
    }
    return CloseHandle(handle);
}

/*
 * The game made some before it loaded this file, and holds the busiest of them while it does. Taken over is what is
 * free or held by this thread, as often as it holds it; a mutex of another thread, or with a name, stays one.
 */
static void adopt_mutexes(void)
{
    LONG (WINAPI *query_mutant)(HANDLE, int, void *, ULONG, ULONG *) =
        (void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtQueryMutant");
    LONG (WINAPI *query_object)(HANDLE, int, void *, ULONG, ULONG *) =
        (void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtQueryObject");
    struct { LONG count; BOOLEAN owned, abandoned; } state;
    struct { USHORT length, size; WCHAR *text; WCHAR room[256]; } name;
    CRITICAL_SECTION *lock;
    ULONG_PTR number;

    for (number = 1; number < ARRAYSIZE(locks); number++) {
        HANDLE handle = (HANDLE)(number << 2);

        if (query_mutant(handle, 0, &state, sizeof(state), NULL) || (state.count != 1 && !state.owned) ||
            query_object(handle, 1, &name, sizeof(name), NULL) || name.length)
            continue;
        if (!(lock = HeapAlloc(GetProcessHeap(), 0, sizeof(*lock))))
            continue;
        InitializeCriticalSection(lock);
        for (; state.count < 1; state.count++) {  /* 1 is free, 0 taken once, -1 twice */
            EnterCriticalSection(lock);
            ReleaseMutex(handle);
        }
        locks[number] = lock;
    }
}

static const struct { const char *name; void *mine; } hooks[] = {
    {"CreateMutexA", (void *)fast_create}, {"WaitForSingleObject", (void *)fast_wait},
    {"ReleaseMutex", (void *)fast_release}, {"CloseHandle", (void *)fast_close},
    {"WaitForMultipleObjects", (void *)fast_wait_any},          /* not every file has this one */
};
#define NEEDED (ARRAYSIZE(hooks) - 1)

/* Where a module keeps the addresses of these functions; whether it has all that belong together. */
static BOOL find_slots(HMODULE file, void **slots[ARRAYSIZE(hooks)])
{
    BYTE *base = (BYTE *)file;
    const IMAGE_NT_HEADERS *nt = (void *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    const IMAGE_DATA_DIRECTORY *table = &nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    const IMAGE_IMPORT_DESCRIPTOR *module = (void *)(base + table->VirtualAddress);
    HMODULE kernel = GetModuleHandleA("kernel32.dll");
    unsigned i;

    if (!table->VirtualAddress)
        return FALSE;
    for (; module->Name; module++) {
        void **slot = (void **)(base + module->FirstThunk);

        if (!lstrcmpiA((char *)base + module->Name, "kernel32.dll"))
            for (; *slot; slot++)
                for (i = 0; i < ARRAYSIZE(hooks); i++)
                    if (*slot == (void *)GetProcAddress(kernel, hooks[i].name))
                        slots[i] = slot;
    }
    for (i = 0; i < NEEDED && slots[i]; i++)
        ;
    return i == NEEDED;
}

/* Puts these functions in place of the ones the game and its sound library import. */
static void hook_mutexes(void)
{
    HMODULE files[] = {GetModuleHandleA(NULL), GetModuleHandleA("mss32.dll")};
    void **slots[ARRAYSIZE(files)][ARRAYSIZE(hooks)] = {0};
    void *before;
    unsigned f, i;

    for (f = 0; f < ARRAYSIZE(files); f++)        /* only together they keep each other's word */
        if (files[f] && !find_slots(files[f], slots[f]))
            return;
    adopt_mutexes();
    for (f = 0; f < ARRAYSIZE(files); f++)
        for (i = 0; i < ARRAYSIZE(hooks); i++)
            if (slots[f][i])
                replace(slots[f][i], hooks[i].mine, &before);
}

static HCURSOR unseen;

static HCURSOR WINAPI visible_cursor(HCURSOR cursor)
{
    HCURSOR before = SetCursor(cursor ? cursor : unseen);

    return before == unseen ? NULL : before;
}

static void hook_cursor(void)
{
    BYTE *base = (BYTE *)GetModuleHandleA(NULL), mask[32 * 4] = {0};
    DWORD points[32 * 32] = {0x01000000};         /* one of 255 parts of black: Wine counts a fully clear one as none */
    const IMAGE_NT_HEADERS *nt = (void *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    const IMAGE_DATA_DIRECTORY *table = &nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    const IMAGE_IMPORT_DESCRIPTOR *module = (void *)(base + table->VirtualAddress);
    void *set = (void *)GetProcAddress(GetModuleHandleA("user32.dll"), "SetCursor"), *before;

    if (!table->VirtualAddress || !(unseen = CreateIcon(NULL, 32, 32, 1, 32, mask, (BYTE *)points)))
        return;
    for (; module->Name; module++) {
        void **slot = (void **)(base + module->FirstThunk);

        if (!lstrcmpiA((char *)base + module->Name, "user32.dll"))
            for (; *slot; slot++)
                if (*slot == set)
                    replace(slot, (void *)visible_cursor, &before);
    }
}

BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, void *reserved)
{
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(self);
        AddVectoredExceptionHandler(1, fill_hole);
        hook_mutexes();
        hook_cursor();
    }
    return TRUE;
}
