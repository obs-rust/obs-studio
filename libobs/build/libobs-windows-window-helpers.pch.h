/* Precompiled header (BUILD.md) for the libobs unity group
 * libobs.windows-window-helpers: the window helpers the window and game
 * capture property lists enumerate windows with, and the saved-window lookup
 * their sources find their window by. C. Every implementation file in the
 * group includes this header and nothing else. */

#pragma once

#include "util/windows/window-helpers.h"
#include "util/windows/window-match.h"

#include <util/windows/obfuscate.h>

#include <dwmapi.h>
#include <psapi.h>
#include <string.h>
