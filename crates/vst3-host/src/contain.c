#include <windows.h>
#include <wchar.h>

#define MAX_CRASHES 32

typedef LONG (NTAPI *query_thread_fn)(HANDLE, ULONG, PVOID, ULONG, PULONG);

typedef struct {
    HMODULE module;
    unsigned long code;
    unsigned long long offset;
} openpt_crash;

static openpt_crash crashes[MAX_CRASHES];
static volatile LONG reserved, ready[MAX_CRASHES];
static HANDLE signal_event;
static query_thread_fn query_thread;
static LPTOP_LEVEL_EXCEPTION_FILTER previous;
static __declspec(thread) int inside;

static HMODULE module_of(const void *addr)
{
    HMODULE m = NULL;
    GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, (LPCWSTR)addr, &m);
    return m;
}

static int is_plugin(HMODULE m)
{
    WCHAR path[1024];
    DWORD n = m ? GetModuleFileNameW(m, path, 1024) : 0;
    if (n == 0 || n >= 1024)
        return 0;
    for (DWORD i = 0; i + 5 <= n; i++)
        if (_wcsnicmp(path + i, L".vst3", 5) == 0)
            return 1;
    return 0;
}

static LONG WINAPI contain(EXCEPTION_POINTERS *e)
{
    if (inside)
        for (;;)
            Sleep(INFINITE);
    void *start = NULL;
    if (query_thread)
        query_thread(GetCurrentThread(), 9, &start, sizeof start, NULL);
    HMODULE owner = module_of(start);
    HMODULE fault = module_of(e->ExceptionRecord->ExceptionAddress);
    HMODULE plugin = is_plugin(owner) ? owner : NULL;
    if (!plugin && owner && owner == GetModuleHandleW(L"ucrtbase.dll") && is_plugin(fault))
        plugin = fault;
    if (!plugin)
        return previous ? previous(e) : EXCEPTION_CONTINUE_SEARCH;
    inside = 1;
    LONG i = InterlockedIncrement(&reserved) - 1;
    if (i < MAX_CRASHES) {
        crashes[i].module = plugin;
        crashes[i].code = e->ExceptionRecord->ExceptionCode;
        crashes[i].offset = (unsigned long long)e->ExceptionRecord->ExceptionAddress - (unsigned long long)fault;
        InterlockedExchange(&ready[i], 1);
        SetEvent(signal_event);
    }
    ExitThread(1);
}

void openpt_contain_install(void)
{
    if (!signal_event) {
        signal_event = CreateEventW(NULL, FALSE, FALSE, NULL);
        query_thread = (query_thread_fn)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryInformationThread");
    }
    LPTOP_LEVEL_EXCEPTION_FILTER old = SetUnhandledExceptionFilter(contain);
    if (old != contain)
        previous = old;
}

void openpt_contain_wait(void)
{
    WaitForSingleObject(signal_event, INFINITE);
}

int openpt_contained(int i, unsigned long *code, unsigned long long *offset, WCHAR *path, unsigned long len)
{
    if (i < 0 || i >= MAX_CRASHES || !ready[i])
        return 0;
    *code = crashes[i].code;
    *offset = crashes[i].offset;
    return (int)GetModuleFileNameW(crashes[i].module, path, len);
}

int openpt_module_crashed(const void *addr)
{
    if (!reserved || !addr)
        return 0;
    HMODULE m = module_of(addr);
    for (int i = 0; i < MAX_CRASHES; i++)
        if (ready[i] && crashes[i].module == m)
            return 1;
    return 0;
}
