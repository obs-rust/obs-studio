#pragma once

#include <stdbool.h>
#include <stddef.h>

struct obs_core_video_mix;

/* obs_video_can_reuse_mix_texture(), moved out of obs-video.c.h (#7283).
 * Neither helper had an EXPORT there, so the declaration stays private to
 * libobs; obs-video.c.h's callers and the ported unity group share it. Hidden,
 * not EXPORT. */

bool obs_video_can_reuse_mix_texture(const struct obs_core_video_mix *mix, size_t *idx);
