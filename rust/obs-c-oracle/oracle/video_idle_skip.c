/* Tier 3 oracle: the extracted libobs/obs-video-idle-skip.c.h (#7288),
 * unmodified, with its function renamed to oracle_* so it can link next to
 * the Rust shim, plus the layout of its input struct as the C sees it. */
#include <stddef.h>

#define obs_video_can_skip_idle_render oracle_obs_video_can_skip_idle_render

#include "obs-video-idle-skip.c.h"

#undef obs_video_can_skip_idle_render

/* In the order of rust/obs-c-oracle/src/video_idle_skip.rs. */
enum {
	ORACLE_VIDEO_IDLE_SKIP_LAYOUT_COUNT = 12,
};

size_t oracle_video_idle_skip_layout(size_t which);

size_t oracle_video_idle_skip_layout(size_t which)
{
	const size_t values[ORACLE_VIDEO_IDLE_SKIP_LAYOUT_COUNT] = {
		sizeof(struct obs_video_idle_skip_input),
		_Alignof(struct obs_video_idle_skip_input),
		offsetof(struct obs_video_idle_skip_input, raw_active),
		offsetof(struct obs_video_idle_skip_input, gpu_active),
		offsetof(struct obs_video_idle_skip_input, display_managed),
		offsetof(struct obs_video_idle_skip_input, enabled_displays),
		offsetof(struct obs_video_idle_skip_input, draw_callbacks),
		offsetof(struct obs_video_idle_skip_input, rendered_callbacks),
		offsetof(struct obs_video_idle_skip_input, pending_frames),
		offsetof(struct obs_video_idle_skip_input, encoder_only_mix),
		offsetof(struct obs_video_idle_skip_input, canvas_mix),
		offsetof(struct obs_video_idle_skip_input, texture_requested),
	};
	return which < ORACLE_VIDEO_IDLE_SKIP_LAYOUT_COUNT ? values[which] : (size_t)-1;
}
