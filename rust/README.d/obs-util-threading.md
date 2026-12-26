# `obs-util::threading`

| C source | Rust | Notes |
|---|---|---|
| `libobs/util/threading-posix.c`, `threading-windows.c` | `obs-util::threading` | Header-inline atomics stay C. Unix keeps the pthread event and the native semaphore (`sem_t` / Mach). Windows uses `CreateEvent` / `CreateSemaphore`, including the manual-reset wake of every waiter and a post at `0x7FFFFFFF` returning -1. `os_set_thread_name` raises `0x406D1388` (caught, MSVC only) and calls `SetThreadDescription`. A NULL out-pointer after a successful create returns `EINVAL` and the kernel object is closed; C writes through the pointer. The boxed handle is not the raw `HANDLE`; both are opaque and neither allocates with `bmalloc`. |
