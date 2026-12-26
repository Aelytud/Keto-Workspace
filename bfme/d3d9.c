/*
 * d3d9.dll in front of DXVK (dxvk_d3d9.dll): forwards every call and repairs one bug of the games.
 *
 * When BFME turns a height map into a bump map it reads the pixel left of the first one, 4 bytes before the
 * locked texture (lotrbfme.exe 2.22 at 0xb9e8c8). DXVK's textures start on a page of their own, and when nothing
 * is mapped before that page the game crashes, at random, mostly while it loads. The value does not matter, so
 * this maps a page of zeros there and lets the read run again. The game files stay untouched, which matches
 * between players depend on.
 */
#include <windows.h>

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

BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, void *reserved)
{
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(self);
        AddVectoredExceptionHandler(1, fill_hole);
    }
    return TRUE;
}
