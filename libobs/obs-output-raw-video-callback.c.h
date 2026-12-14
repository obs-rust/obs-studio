#include "libobs/build/libobs.pch.h"

/* The frame a raw output receives from the video mix (#6734). Moved
 * verbatim out of obs-output.c.h. */

static inline bool data_active(struct obs_output *output);

static void default_raw_video_callback(void *param, struct video_data *frame)
{
	struct obs_output *output = param;

	if (video_pause_check(&output->pause, frame->timestamp))
		return;

	if (data_active(output)) {
		const uint64_t profiler_start = obs_output_profiler_begin();
		output->info.raw_video(output->context.data, frame);
		obs_output_profiler_end(&output->profiler, profiler_start);
	}
	os_atomic_inc_long(&output->total_frames);
}
