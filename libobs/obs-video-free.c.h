#include "libobs/build/libobs.pch.h"

/* obs_free_video_mix(), obs_free_video() and obs_free_graphics(), moved out of
 * obs.c.h byte for byte (#6478); since #7953 obs_shutdown() frees the task
 * queue, which a reset keeps. obs_free_render_textures() is obs.c.h's static
 * and stays there; the one call to it goes through the private adapter of
 * obs-video-free-fields.c.h, which is what the Rust shims reach too. Every
 * other call is the function of that name. obs-video-free.h declares this
 * file's three, and the precompiled header pulls it in. */

/* obs.c.h's static, reached through the core group's adapter. */
void obs_video_free_mix_render_textures(struct obs_core_video_mix *video);

void obs_free_video_mix(struct obs_core_video_mix *video)
{
	if (video->video) {
		video_output_close(video->video);
		video->video = NULL;

		obs_video_free_mix_render_textures(video);

		deque_free(&video->vframe_info_buffer);
		deque_free(&video->vframe_info_buffer_gpu);

		os_atomic_store_bool(&video->texture_rendered, false);
		memset(video->textures_copied, 0, sizeof(video->textures_copied));
		video->texture_converted = false;

		pthread_mutex_destroy(&video->gpu_encoder_mutex);
		pthread_mutex_init_value(&video->gpu_encoder_mutex);
		pthread_cond_destroy(&video->gpu_encoder_teardown_cond);
		pthread_mutex_destroy(&video->gpu_encoder_lifecycle_mutex);
		pthread_mutex_init_value(&video->gpu_encoder_lifecycle_mutex);
		da_free(video->gpu_encoders);

		video->gpu_encoder_active = 0;
		video->cur_texture = 0;
	}
	bfree(video);
}

void obs_free_video(void)
{
	pthread_mutex_lock(&obs->video.mixes_mutex);
	size_t num_views = 0;
	for (size_t i = 0; i < obs->video.mixes.num; i++) {
		struct obs_core_video_mix *video = obs->video.mixes.array[i];
		if (video && video->view)
			num_views++;
		obs_free_video_mix(video);
		obs->video.mixes.array[i] = NULL;
	}
	da_free(obs->video.mixes);
	if (num_views > 0)
		blog(LOG_WARNING, "Number of remaining views: %ld", num_views);
	pthread_mutex_unlock(&obs->video.mixes_mutex);

	for (size_t i = 0; i < obs->video.ready_encoder_groups.num; i++) {
		obs_weak_encoder_release(obs->video.ready_encoder_groups.array[i]);
	}
	da_free(obs->video.ready_encoder_groups);
}

void obs_free_graphics(void)
{
	struct obs_core_video *video = &obs->video;

	if (video->graphics) {
		gs_enter_context(video->graphics);
		memset(&video->conversion_effect_cache, 0, sizeof(video->conversion_effect_cache));

		gs_texture_destroy(video->transparent_texture);

		gs_samplerstate_destroy(video->point_sampler);

		gs_effect_destroy(video->default_effect);
		gs_effect_destroy(video->default_rect_effect);
		gs_effect_destroy(video->opaque_effect);
		gs_effect_destroy(video->solid_effect);
		gs_effect_destroy(video->conversion_effect);
		gs_effect_destroy(video->bicubic_effect);
		gs_effect_destroy(video->repeat_effect);
		gs_effect_destroy(video->lanczos_effect);
		gs_effect_destroy(video->area_effect);
		gs_effect_destroy(video->bilinear_lowres_effect);
		video->default_effect = NULL;

		gs_leave_context();

		gs_destroy(video->graphics);
		video->graphics = NULL;
	}
}
