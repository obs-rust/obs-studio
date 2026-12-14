/* Precompiled header (BUILD.md) for the libobs unity groups
 * libobs.ported-window-helpers-metadata-windows and
 * libobs.rust-window-helpers-metadata-windows: the window helpers' metadata
 * functions, and the hybrid adapter around their obfuscated OpenProcess
 * lookup. C. Every implementation file in the groups includes this header and
 * nothing else. */

#pragma once

#include "util/windows/window-helpers.h"
#include "util/windows/window-match.h"
#include "util/windows/obfuscate.h"

#include <psapi.h>

#include <stdlib.h>
