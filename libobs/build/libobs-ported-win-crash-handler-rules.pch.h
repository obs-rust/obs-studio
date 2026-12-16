/* Precompiled header (BUILD.md) for the libobs unity group
 * libobs.ported-win-crash-handler-rules. The crash handler's decisions take
 * no Windows type, so the C oracle and the C test can compile them on every
 * OS. The implementation file includes this header and nothing else. */

#pragma once

/* obs-win-crash-handler-rules.c */
#include "libobs/obs-win-crash-handler-rules.h"
/* the crash report rules the decisions call */
#include "libobs/obs-win-crash-report.h"
