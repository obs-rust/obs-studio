/* Unity group (BUILD.md): the C half of the Windows core module loader
 * (#7073). Every path template, absolute-path lookup, dstr operation, core
 * module table read, find and log is a step here; the safe core in
 * rust/obs-core/src/module_load_core_win.rs decides which one runs and in what
 * order. */

#include "libobs/build/libobs-ported-core-module-loader-win.pch.h"

#include "libobs/obs-core-modules-loader-win-adapter.c.h"
