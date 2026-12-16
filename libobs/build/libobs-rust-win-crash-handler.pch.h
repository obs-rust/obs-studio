/* Precompiled header (BUILD.md) for the libobs unity group
 * libobs.rust-win-crash-handler. C, the hybrid's C half: the exception filter
 * that Windows registers and that calls the Rust body. It shares the ported
 * group's Windows, DbgHelp, toolhelp and registry includes, with the adapter
 * built external so rust/obs-core/src/ffi/win_crash_handler.rs can call it. */

#pragma once

#define OBS_WIN_CRASH_HANDLER_ADAPTER_EXTERNAL

#include "libobs/build/libobs-ported-win-crash-handler.pch.h"
