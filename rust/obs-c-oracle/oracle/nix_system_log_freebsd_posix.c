/* Test-only oracle: the original libobs/obs-nix-system-log.c.h as FreeBSD
 * compiles it, on Linux, over the fixture host of nix_system_log_host.h. */
#if defined(__linux__)

#include "nix_system_log_host.h"

#undef __linux__
#define __FreeBSD__ 1
#define log_system_info oracle_nsl_log_freebsd
#include "libobs/obs-nix-system-log.c.h"

#else
typedef int oracle_nsl_freebsd_linux_only;
#endif
