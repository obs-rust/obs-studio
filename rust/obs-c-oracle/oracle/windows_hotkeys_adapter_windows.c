/* Test-only oracle: the hybrid's C half of the Windows hotkey platform
 * (#7074), libobs/obs-windows-hotkeys-adapter.c.h, in a translation unit of
 * its own, so the extraction and then the Rust port of the reference file
 * are compiled by the test build as well as by libobs. Its steps are what
 * the reference calls; the fakes and the trace live in
 * windows_hotkeys_windows.c.
 *
 * windows_hotkeys_host.h renames the libobs, Win32 and key map calls to the
 * oracle's fakes, so this file needs none of its own. Windows-only. */

#include "windows_hotkeys_host.h"
#include "obs-windows-hotkeys-adapter.c.h"
