/*
 * Force-included (/FI) into standalone Windows Rust-static Tier 2 test
 * executables and their C support archives only (#5975, #6102). It drops
 * EXPORT's __declspec(dllexport) so unreachable support functions are not
 * pinned as /OPT:REF roots, without changing the public util/c99defs.h.
 */
#pragma once

#include "../../libobs/util/c99defs.h"

#undef EXPORT
#define EXPORT
