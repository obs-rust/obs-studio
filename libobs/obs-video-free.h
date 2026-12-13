#pragma once

#include "obs-internal.h"

/* obs_free_video_mix(), obs_free_video() and obs_free_graphics(), moved out of
 * obs.c.h byte for byte (#6478). None of the three had an EXPORT there, so the
 * declarations stay private to libobs; the ported unity group, the field
 * adapters and obs.c.h's own callers share them. */

void obs_free_video_mix(struct obs_core_video_mix *video);
void obs_free_video(void);
void obs_free_graphics(void);
