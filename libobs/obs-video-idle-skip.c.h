#include "libobs/build/libobs-ported-video-idle-skip.pch.h"

/* obs_video_can_skip_idle_render(), moved out of obs-video-idle-skip.h byte
 * for byte (#7288). The decision input stays in the header; obs-video.c.h
 * calls this once per output frame. */

bool obs_video_can_skip_idle_render(const struct obs_video_idle_skip_input *in)
{
	if (!in)
		return false;
	if (in->raw_active || in->gpu_active)
		return false;
	if (in->draw_callbacks > 0 || in->rendered_callbacks > 0)
		return false;
	if (in->pending_frames > 0)
		return false;
	if (in->encoder_only_mix)
		return true;
	if (!in->display_managed)
		return false;
	if (in->enabled_displays == 0)
		return true;
	return in->canvas_mix && !in->texture_requested;
}
