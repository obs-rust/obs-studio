#include "libobs/build/libobs.pch.h"

/* Private adapter for the Rust obs_video_tick_sources()
 * (obs-core::tick_sources, #7179): the snapshot stays C-owned, cleared each
 * frame and da_free()d only at shutdown. The original is in
 * obs-video-tick-sources.c.h (group libobs.ported-video-tick-sources). */

struct darray *obs_video_tick_sources_array(struct obs_core_data *data)
{
	return &data->sources_to_tick.da;
}
