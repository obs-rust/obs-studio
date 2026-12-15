/* Precompiled header (BUILD.md) for the libobs unity groups
 * libobs.ported-window-helpers-windows and libobs.rust-window-helpers-windows:
 * the window helpers the window and game capture property lists enumerate
 * windows with, and the saved-window lookup their sources find their window
 * by, and the hybrid adapter around their obs_property_* / obs_data_* calls.
 * C. Every implementation file in the groups includes this header and nothing
 * else. */

#pragma once

#include "util/windows/window-helpers.h"
#include "util/windows/window-match.h"

#include <util/windows/obfuscate.h>

#include <dwmapi.h>
#include <string.h>
