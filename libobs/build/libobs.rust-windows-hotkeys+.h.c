/* Unity group (BUILD.md): the C half of the Windows hotkey platform
 * (#7074). Every allocation, Win32 call, translation and name lookup,
 * dstr call and windows_keys call is a step here; the safe core in
 * rust/obs-hotkey/src/windows_hotkeys.rs decides which one runs and in
 * what order. */

#include "libobs/build/libobs-ported-windows-hotkeys.pch.h"

#include "libobs/obs-windows-hotkeys-adapter.c.h"
