#include "libobs/build/libobs.pch.h"

/* obs_reset_video() and obs_reset_video_internal(), moved out of obs.c.h
 * byte for byte (#6469); the reset mutex around them is #6495's. The five video steps of obs.c.h and the graphics
 * field are reached through the private adapters of
 * obs-video-reset-fields.c.h, which the core unity group compiles; the
 * re-pointing helpers are obs-video-reset-repoint.c.h's. Every other call is
 * the function the original made. */

void collect_mix_videos(struct freed_video **out, size_t *out_num);
void repoint_outputs(struct freed_video *freed, size_t num);
void unbind_encoders(const struct freed_video *freed, size_t num, struct unbound_encoder **out, size_t *out_num);
void rebind_encoders(struct unbound_encoder *unbound, size_t num);
bool outputs_starting(void);
void release_freed_videos(struct freed_video *freed, size_t num);

void obs_video_reset_lock(void);
void obs_video_reset_unlock(void);
bool obs_video_reset_graphics_present(void);
int obs_video_reset_init_graphics(struct obs_video_info *ovi);
void obs_video_reset_free_graphics(void);
int obs_video_reset_init_video(struct obs_video_info *ovi);
void obs_video_reset_stop_video(void);
void obs_video_reset_free_video(void);

static int obs_reset_video_locked(struct obs_video_info *ovi);
static int obs_reset_video_internal(struct obs_video_info *ovi);

int obs_reset_video(struct obs_video_info *ovi)
{
	/* The gates, in order (obs_core_setup_rules_video_gate()): each step
	 * is asked after its own read, so a call is made only when every
	 * gate before it passed, as before. */
	int gate = obs_core_setup_rules_video_gate(OBS_CORE_SETUP_RULES_VIDEO_CORE, obs != NULL);
	if (gate != OBS_CORE_SETUP_RULES_VIDEO_GO)
		return gate;

	/* A reset joins the graphics thread and frees the mixes: a second one
	 * waits here, and its gates then read the state the first one left. */
	obs_video_reset_lock();
	int ret = obs_reset_video_locked(ovi);
	obs_video_reset_unlock();
	return ret;
}

static int obs_reset_video_locked(struct obs_video_info *ovi)
{
	/* don't allow changing of video settings if active, or about to be. */
	int gate = obs_core_setup_rules_video_gate(OBS_CORE_SETUP_RULES_VIDEO_ACTIVE, obs_video_active());
	if (gate != OBS_CORE_SETUP_RULES_VIDEO_GO)
		return gate;
	gate = obs_core_setup_rules_video_gate(OBS_CORE_SETUP_RULES_VIDEO_STARTING, outputs_starting());
	if (gate != OBS_CORE_SETUP_RULES_VIDEO_GO)
		return gate;
	/* Neither check above is a snapshot: an output already connecting can
	 * finish between them. The reset lock holds off new starts; ask again
	 * before anything is torn down. */
	gate = obs_core_setup_rules_video_gate(OBS_CORE_SETUP_RULES_VIDEO_ACTIVE, obs_video_active());
	if (gate != OBS_CORE_SETUP_RULES_VIDEO_GO)
		return gate;

	gate = obs_core_setup_rules_video_gate(OBS_CORE_SETUP_RULES_VIDEO_OUTPUT_SIZE,
					       obs_video_output_size_valid(ovi->output_width, ovi->output_height));
	if (gate != OBS_CORE_SETUP_RULES_VIDEO_GO)
		return gate;
	gate = obs_core_setup_rules_video_gate(OBS_CORE_SETUP_RULES_VIDEO_BASE_SIZE,
					       obs_video_size_valid(ovi->base_width, ovi->base_height));
	if (gate != OBS_CORE_SETUP_RULES_VIDEO_GO)
		return gate;

	/* the frame interval is fps_den / fps_num */
	if (!ovi->fps_num || !ovi->fps_den)
		return OBS_VIDEO_INVALID_PARAM;

	struct freed_video *freed;
	size_t num_freed;
	collect_mix_videos(&freed, &num_freed);

	/* Lets plugins drop video_t pointers they hold (obs_get_video(),
	 * obs_view_add()) before the mixes are freed. */
	calldata_t release_params = {0};
	signal_handler_signal(obs->signals, "core_video_release", &release_params);

	struct unbound_encoder *unbound;
	size_t num_unbound;
	unbind_encoders(freed, num_freed, &unbound, &num_unbound);

	obs_video_reset_stop_video();
	obs_free_canvas_mixes();
	obs_video_reset_free_video();

	int ret = obs_reset_video_internal(ovi);

	repoint_outputs(freed, num_freed);
	rebind_encoders(unbound, num_unbound);
	release_freed_videos(freed, num_freed);
	return ret;
}

static int obs_reset_video_internal(struct obs_video_info *ovi)
{
	obs_video_align_output_size(&ovi->output_width, &ovi->output_height);

	if (!obs_video_reset_graphics_present()) {
		int errorcode = obs_video_reset_init_graphics(ovi);
		if (errorcode != OBS_VIDEO_SUCCESS) {
			obs_video_reset_free_graphics();
			return errorcode;
		}
	}

	const char *scale_type_name = obs_video_scale_type_name(ovi->scale_type);

	bool yuv = format_is_yuv(ovi->output_format);
	const char *yuv_format = get_video_colorspace_name(ovi->colorspace);
	const char *yuv_range = get_video_range_name(ovi->output_format, ovi->range);

	blog(LOG_INFO, "---------------------------------");
	blog(LOG_INFO,
	     "video settings reset:\n"
	     "\tbase resolution:   %dx%d\n"
	     "\toutput resolution: %dx%d\n"
	     "\tdownscale filter:  %s\n"
	     "\tfps:               %d/%d\n"
	     "\tformat:            %s\n"
	     "\tYUV mode:          %s%s%s",
	     ovi->base_width, ovi->base_height, ovi->output_width, ovi->output_height, scale_type_name, ovi->fps_num,
	     ovi->fps_den, get_video_format_name(ovi->output_format), yuv ? yuv_format : "None", yuv ? "/" : "",
	     yuv ? yuv_range : "");

	source_profiler_reset_video(ovi);

	return obs_video_reset_init_video(ovi);
}
