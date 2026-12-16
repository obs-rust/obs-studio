/* Unity group (BUILD.md): the hybrid's C half of the crash handler, the
 * exception filter that calls the safe core in
 * rust/obs-core/src/win_crash_handler.rs through
 * rust/obs-core/src/ffi/win_crash_handler.rs. */

#include "libobs/build/libobs-rust-win-crash-handler.pch.h"

#include "libobs/obs-win-crash-handler-trampoline.c.h"
