/* Precompiled header (BUILD.md) for the two libobs unity groups of the
 * Windows hotkey platform (#7074): libobs.ported-windows-hotkeys. C, the C
 * reference, and libobs.rust-windows-hotkeys. C, the adapter the hybrid
 * keeps. Every implementation file in either group includes this header
 * and nothing else: the includes and macro setup below are theirs, in
 * group and file order. */

#pragma once

#include <windows.h>

#include "obs-internal.h"
#include "obs.h"
#include "obs-hotkey.h"
#include "obs-windows-keys.h"
#include "util/dstr.h"

#include "obs-windows-hotkeys-adapter.h"
