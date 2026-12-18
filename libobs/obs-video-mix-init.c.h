#include "libobs/build/libobs.pch.h"

/* obs_init_video_mix() and obs_create_video_mix(), moved out of obs.c.h
 * before their Rust port (#7097). obs_free_render_textures() is obs.c.h's
 * static, defined later in the core unity group; the forward declaration
 * below matches obs.c.h's. */

static void obs_free_render_textures(struct obs_core_video_mix *video);

static int obs_init_video_mix(struct obs_video_info *ovi, struct obs_core_video_mix *video)
{
	struct video_output_info vi;

	pthread_mutex_init_value(&video->gpu_encoder_mutex);
	pthread_mutex_init_value(&video->gpu_encoder_lifecycle_mutex);

	make_video_info(&vi, ovi);
	video->ovi = *ovi;

	/* main view graphics thread drives all frame output,
	 * so share FPS settings for aux views */
	pthread_mutex_lock(&obs->video.mixes_mutex);
	size_t num = obs->video.mixes.num;
	if (num && obs->data.main_canvas->mix) {
		struct obs_video_info main_ovi = obs->data.main_canvas->mix->ovi;
		video->ovi.fps_num = main_ovi.fps_num;
		video->ovi.fps_den = main_ovi.fps_den;
	}
	pthread_mutex_unlock(&obs->video.mixes_mutex);

	video->gpu_conversion = ovi->gpu_conversion;
	video->gpu_was_active = false;
	video->raw_was_active = false;
	video->was_active = false;

	set_video_matrix(video, &vi);

	int errorcode = video_output_open(&video->video, &vi);
	if (errorcode != VIDEO_OUTPUT_SUCCESS) {
		if (errorcode == VIDEO_OUTPUT_INVALIDPARAM) {
			blog(LOG_ERROR, "Invalid video parameters specified");
			return OBS_VIDEO_INVALID_PARAM;
		} else {
			blog(LOG_ERROR, "Could not open video output");
		}
		return OBS_VIDEO_FAIL;
	}

	if (pthread_mutex_init(&video->gpu_encoder_mutex, NULL) != 0) {
		blog(LOG_ERROR, "Could not initialize GPU encoder mutex");
		goto fail_video_output;
	}
	if (pthread_mutex_init(&video->gpu_encoder_lifecycle_mutex, NULL) != 0) {
		blog(LOG_ERROR, "Could not initialize GPU encoder lifecycle mutex");
		goto fail_gpu_encoder_mutex;
	}
	if (pthread_cond_init(&video->gpu_encoder_teardown_cond, NULL) != 0) {
		blog(LOG_ERROR, "Could not initialize GPU encoder teardown condition variable");
		goto fail_gpu_encoder_lifecycle_mutex;
	}
	video->gpu_encoder_tearing_down = false;

	gs_enter_context(obs->video.graphics);

	if (video->gpu_conversion && !obs_init_gpu_conversion(video)) {
		gs_leave_context();
		obs_free_render_textures(video);
		blog(LOG_ERROR, "Could not initialize GPU video conversion textures");
		goto fail_gpu_encoder_teardown_cond;
	}
	if (!obs_init_textures(video)) {
		gs_leave_context();
		obs_free_render_textures(video);
		blog(LOG_ERROR, "Could not initialize video mix textures");
		goto fail_gpu_encoder_teardown_cond;
	}

	gs_leave_context();

	return OBS_VIDEO_SUCCESS;

fail_gpu_encoder_teardown_cond:
	pthread_cond_destroy(&video->gpu_encoder_teardown_cond);
fail_gpu_encoder_lifecycle_mutex:
	pthread_mutex_destroy(&video->gpu_encoder_lifecycle_mutex);
	pthread_mutex_init_value(&video->gpu_encoder_lifecycle_mutex);
fail_gpu_encoder_mutex:
	pthread_mutex_destroy(&video->gpu_encoder_mutex);
	pthread_mutex_init_value(&video->gpu_encoder_mutex);
fail_video_output:
	video_output_close(video->video);
	video->video = NULL;
	return OBS_VIDEO_FAIL;
}

struct obs_core_video_mix *obs_create_video_mix(struct obs_video_info *ovi)
{
	struct obs_core_video_mix *video = bzalloc(sizeof(struct obs_core_video_mix));
	if (obs_init_video_mix(ovi, video) != OBS_VIDEO_SUCCESS) {
		bfree(video);
		video = NULL;
	}
	return video;
}
