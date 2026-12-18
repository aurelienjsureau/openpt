#include <windows.h>

typedef long (__stdcall *openpt_process_fn)(void *self, void *data);

long openpt_guarded_process(openpt_process_fn f, void *self, void *data, unsigned long *code)
{
    __try {
        return f(self, data);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        *code = GetExceptionCode();
        return -1;
    }
}

unsigned long openpt_guarded_call(void (*f)(void *ctx), void *ctx)
{
    __try {
        f(ctx);
        return 0;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return GetExceptionCode();
    }
}
