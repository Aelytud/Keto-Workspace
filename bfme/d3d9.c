/*
 * d3d9.dll in front of DXVK (dxvk_d3d9.dll): forwards every call and repairs one bug of the games.
 *
 * When BFME turns a height map into a bump map it reads the pixel left of the first one, 4 bytes before the
 * locked texture (lotrbfme.exe 2.22 at 0xb9e8c8). DXVK's textures start on a page of their own, and when nothing
 * is mapped before that page the game crashes, at random, mostly while it loads. The value does not matter, so
 * this maps a page of zeros there and lets the read run again. The game files stay untouched, which matches
 * between players depend on.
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
    if (now.QuadPart - written.QuadPart >= frequency.QuadPart) {
        char line[64];
        DWORD done;
        HANDLE file = CreateFileA(FRAMES, GENERIC_WRITE, FILE_SHARE_READ, NULL, CREATE_ALWAYS, 0, NULL);

        if (file != INVALID_HANDLE_VALUE) {
            WriteFile(file, line, snprintf(line, sizeof(line), "%llu %.1f\n", frames, longest), &done, NULL);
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

BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, void *reserved)
{
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(self);
        AddVectoredExceptionHandler(1, fill_hole);
    }
    return TRUE;
}
