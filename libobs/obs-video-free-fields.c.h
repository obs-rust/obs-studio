#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_free_video_mix(), obs_free_video() and
 * obs_free_graphics() (#6478): every field of struct obs_core_video_mix and
 * struct obs_core_video they touch stays C, so Rust never mirrors either. The
 * gates and the order are the Rust shim's; the C reference
 * (obs-video-free.c.h) reaches the same steps through here. */

/* obs.c.h's static, later in this core unity group. */
static void obs_free_render_textures(struct obs_core_video_mix *video);

bool obs_video_free_mix_has_video(const struct obs_core_video_mix *video);
bool obs_video_free_mix_has_video(const struct obs_core_video_mix *video)
{
	return video->video != NULL;
}

void obs_video_free_mix_close_video(struct obs_core_video_mix *video);
void obs_video_free_mix_close_video(struct obs_core_video_mix *video)
{
	video_output_close(video->video);
	video->video = NULL;
}

void obs_video_free_mix_render_textures(struct obs_core_video_mix *video);
void obs_video_free_mix_render_textures(struct obs_core_video_mix *video)
{
	obs_free_render_textures(video);
}

void obs_video_free_mix_free_buffers(struct obs_core_video_mix *video);
void obs_video_free_mix_free_buffers(struct obs_core_video_mix *video)
{
	deque_free(&video->vframe_info_buffer);
	deque_free(&video->vframe_info_buffer_gpu);

	os_atomic_store_bool(&video->texture_rendered, false);
	memset(video->textures_copied, 0, sizeof(video->textures_copied));
	video->texture_converted = false;
}

void obs_video_free_mix_reset_encoder_state(struct obs_core_video_mix *video);
void obs_video_free_mix_reset_encoder_state(struct obs_core_video_mix *video)
{
	pthread_mutex_destroy(&video->gpu_encoder_mutex);
	pthread_mutex_init_value(&video->gpu_encoder_mutex);
	pthread_cond_destroy(&video->gpu_encoder_teardown_cond);
	pthread_mutex_destroy(&video->gpu_encoder_lifecycle_mutex);
	pthread_mutex_init_value(&video->gpu_encoder_lifecycle_mutex);
	da_free(video->gpu_encoders);

	video->gpu_encoder_active = 0;
	video->cur_texture = 0;
}

void obs_video_free_mix_free(struct obs_core_video_mix *video);
void obs_video_free_mix_free(struct obs_core_video_mix *video)
{
	bfree(video);
}

/* The mix list, locked for the whole walk as the original held it. */
void obs_video_free_mixes_lock(void);
void obs_video_free_mixes_lock(void)
{
	pthread_mutex_lock(&obs->video.mixes_mutex);
}

void obs_video_free_mixes_unlock(void);
void obs_video_free_mixes_unlock(void)
{
	pthread_mutex_unlock(&obs->video.mixes_mutex);
}

size_t obs_video_free_mixes_count(void);
size_t obs_video_free_mixes_count(void)
{
	return obs->video.mixes.num;
}

/* The entry as the original dereferenced it: no null test on the list's side. */
struct obs_core_video_mix *obs_video_free_mixes_at(size_t index);
struct obs_core_video_mix *obs_video_free_mixes_at(size_t index)
{
	return obs->video.mixes.array[index];
}

void obs_video_free_mixes_clear(size_t index);
void obs_video_free_mixes_clear(size_t index)
{
	obs->video.mixes.array[index] = NULL;
}

bool obs_video_free_mix_has_view(const struct obs_core_video_mix *video);
bool obs_video_free_mix_has_view(const struct obs_core_video_mix *video)
{
	return video->view != NULL;
}

void obs_video_free_mixes_da_free(void);
void obs_video_free_mixes_da_free(void)
{
	da_free(obs->video.mixes);
}

void obs_video_free_log_remaining_views(size_t num_views);
void obs_video_free_log_remaining_views(size_t num_views)
{
	blog(LOG_WARNING, "Number of remaining views: %ld", num_views);
}

size_t obs_video_free_ready_group_count(void);
size_t obs_video_free_ready_group_count(void)
{
	return obs->video.ready_encoder_groups.num;
}

void obs_video_free_ready_group_release(size_t index);
void obs_video_free_ready_group_release(size_t index)
{
	obs_weak_encoder_release(obs->video.ready_encoder_groups.array[index]);
}

void obs_video_free_ready_groups_free(void);
void obs_video_free_ready_groups_free(void)
{
	da_free(obs->video.ready_encoder_groups);
}

void obs_video_free_tasks(void);
void obs_video_free_tasks(void)
{
	deque_free(&obs->video.tasks);
}

/* The graphics device: the gate, the context and the handles it owns. */
bool obs_video_free_graphics_present(void);
bool obs_video_free_graphics_present(void)
{
	return obs->video.graphics != NULL;
}

void obs_video_free_graphics_enter(void);
void obs_video_free_graphics_enter(void)
{
	gs_enter_context(obs->video.graphics);
}

void obs_video_free_graphics_destroy_texture(void);
void obs_video_free_graphics_destroy_texture(void)
{
	gs_texture_destroy(obs->video.transparent_texture);
}

void obs_video_free_graphics_destroy_sampler(void);
void obs_video_free_graphics_destroy_sampler(void)
{
	gs_samplerstate_destroy(obs->video.point_sampler);
}

void obs_video_free_graphics_destroy_effects(void);
void obs_video_free_graphics_destroy_effects(void)
{
	struct obs_core_video *video = &obs->video;
	memset(&video->conversion_effect_cache, 0, sizeof(video->conversion_effect_cache));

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
}

void obs_video_free_graphics_leave(void);
void obs_video_free_graphics_leave(void)
{
	gs_leave_context();
}

void obs_video_free_graphics_destroy(void);
void obs_video_free_graphics_destroy(void)
{
	gs_destroy(obs->video.graphics);
	obs->video.graphics = NULL;
}
