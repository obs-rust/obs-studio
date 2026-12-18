#pragma once

/* obs_video_active_states_update(), moved out of obs-video.c.h (#7182). None
 * of the functions had an EXPORT there, so the declaration stays private to
 * libobs; obs-video.c.h's caller and the ported unity group share it. */

void obs_video_active_states_update(void);
