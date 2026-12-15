/* Precompiled header (BUILD.md) for the libobs unity group
 * libobs.windows-crash-handler-rules. The crash handler's decisions take no
 * Windows type and need no OBS_VERSION, so this header, its group and its C
 * test build on every OS. Its implementation file includes this header and
 * nothing else. */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#include "libobs/obs-win-crash-handler-rules.h"
#include "libobs/obs-win-crash-report.h"
