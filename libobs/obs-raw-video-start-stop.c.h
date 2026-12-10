#include "libobs/build/libobs.pch.h"

void start_raw_video(video_t *v, const struct video_scale_info *conversion, uint32_t frame_rate_divisor,
		     void (*callback)(void *param, struct video_data *frame), void *param)
{
	struct obs_core_video_mix *video = get_mix_for_video(v);

	// TODO: Make affected outputs use views/canvasses, and revert this later.
	// https://github.com/obsproject/obs-studio/pull/12379
	// https://github.com/obsproject/obs-studio/issues/12366
	if (video_output_connect2(v, conversion, frame_rate_divisor, callback, param) && video)
		os_atomic_inc_long(&video->raw_active);
}

void stop_raw_video(video_t *v, void (*callback)(void *param, struct video_data *frame), void *param)
{
	struct obs_core_video_mix *video = get_mix_for_video(v);

	// TODO: Make affected outputs use views/canvasses, and revert this later.
	// https://github.com/obsproject/obs-studio/pull/12379
	// https://github.com/obsproject/obs-studio/issues/12366
	if (video_output_disconnect2(v, callback, param) && video)
		os_atomic_dec_long(&video->raw_active);
}
