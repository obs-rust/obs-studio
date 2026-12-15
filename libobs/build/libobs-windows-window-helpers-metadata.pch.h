/* Precompiled header (BUILD.md) for the libobs unity group
 * libobs.windows-window-helpers-metadata: the window helpers' metadata
 * functions, split from window-helpers.c so rust/obs-util can replace them.
 * C. Every implementation file in the group includes this header and nothing
 * else. */

#pragma once

#include "util/windows/window-helpers.h"
#include "util/windows/window-match.h"
#include "util/windows/obfuscate.h"

#include <psapi.h>
#include <stdlib.h>
