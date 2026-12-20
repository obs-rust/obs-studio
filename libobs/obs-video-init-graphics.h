#pragma once

#include "obs-internal.h"

/* obs_init_graphics(), moved out of obs.c.h (#7183). It had no EXPORT there,
 * so the declaration stays private to libobs; the ported unity group, the
 * field adapters and obs.c.h's own callers share it. */

int obs_init_graphics(struct obs_video_info *ovi);
