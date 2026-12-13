#pragma once

#include "obs-internal.h"

/* obs_init_video() and stop_video(), moved out of obs.c.h byte for byte
 * (#6475); restore_canvases() stays in obs.c.h, later in the core unity group.
 * The ported unity group, the field adapters and obs.c.h's own callers share
 * these declarations, so none of them declares the others `static`. */

int obs_init_video(struct obs_video_info *ovi);
void stop_video(void);
bool restore_canvases(void);
