#include "libobs/build/libobs.pch.h"

/* Private adapter for the Rust obs_video_tick_callbacks_call()
 * (obs-core::tick_callbacks, #7162): the array stays C-owned. The original is
 * in obs-video-tick-callbacks.c.h (group libobs.ported-video-tick-callbacks). */

struct darray *obs_video_tick_callbacks_array(struct obs_core_data *data)
{
	return &data->tick_callbacks.da;
}
