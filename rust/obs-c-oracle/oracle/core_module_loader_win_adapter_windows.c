/* Test-only oracle: the adapter of the Windows core module loader (#7073) the
 * hybrid keeps, compiled from obs-core-modules-loader-win-adapter.c.h with
 * the oracle host's renames, so its absolute-path, find and log steps run
 * against the fakes in core_module_loader_win_windows.c and land in the same
 * trace as the reference. Windows-only. */
#include "core_module_loader_win_host.h"

#include "libobs/obs-core-modules-loader-win-adapter.c.h"
