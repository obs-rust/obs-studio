/* Test-only link unit: the hybrid's C half, libobs/obs-win-crash-handler-
 * trampoline.c.h, with the private Windows adapter built external by its
 * hybrid PCH. libobs compiles the same group into the library; the Rust test
 * executable links obs-core's exported crash-handler entries, so their C
 * adapter and filter-install symbols have to exist here too. Windows-only. */

#ifndef OBS_VERSION
#define OBS_VERSION "31.0.0"
#endif

/* strlwr() in the adapter is deprecated by the UCRT (C4996 at /W4 /WX). */
#define _CRT_NONSTDC_NO_DEPRECATE
/* The shipped libobs Windows build uses the wide Windows entry points. */
#ifndef UNICODE
#define UNICODE
#endif
#ifndef _UNICODE
#define _UNICODE
#endif

#include "libobs/obs-win-crash-handler-trampoline.c.h"

/* obs-windows.c.h, compiled into libobs beside the adapter, owns this shared
 * DbgHelp initialized flag; the test executable does not link that unit. */
bool sym_initialize_called;
