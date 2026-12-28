/* Test-only oracle: the original libobs/obs-nix-system-log.c.h as OpenBSD
 * compiles it, on Linux, over the fixture host of nix_system_log_host.h. */
#if defined(__linux__)

#include "nix_system_log_host.h"

#undef __linux__
#define __OpenBSD__ 1
#define log_system_info oracle_nsl_log_openbsd
/* OpenBSD compiles the processor lines but does not log them. */
#pragma GCC diagnostic ignored "-Wunused-function"
#include "libobs/obs-nix-system-log.c.h"

#else
typedef int oracle_nsl_openbsd_linux_only;
#endif
