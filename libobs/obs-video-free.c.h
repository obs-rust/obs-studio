#include "libobs/build/libobs.pch.h"

/* obs_free_video_mix(), obs_free_video() and obs_free_graphics(), moved out of
 * obs.c.h byte for byte (#6478). obs_free_render_textures() is still obs.c.h's
 * static, reached through the private adapter of obs-video-free-fields.c.h;
 * every other call is the function of that name. */

bool obs_video_free_mix_has_video(const struct obs_core_video_mix *video);
void obs_video_free_mix_close_video(struct obs_core_video_mix *video);
void obs_video_free_mix_render_textures(struct obs_core_video_mix *video);
void obs_video_free_mix_free_buffers(struct obs_core_video_mix *video);
void obs_video_free_mix_reset_encoder_state(struct obs_core_video_mix *video);
void obs_video_free_mix_free(struct obs_core_video_mix *video);

void obs_video_free_mixes_lock(void);
void obs_video_free_mixes_unlock(void);
size_t obs_video_free_mixes_count(void);
struct obs_core_video_mix *obs_video_free_mixes_at(size_t index);
void obs_video_free_mixes_clear(size_t index);
bool obs_video_free_mix_has_view(const struct obs_core_video_mix *video);
void obs_video_free_mixes_da_free(void);
void obs_video_free_log_remaining_views(size_t num_views);

size_t obs_video_free_ready_group_count(void);
void obs_video_free_ready_group_release(size_t index);
void obs_video_free_ready_groups_free(void);
void obs_video_free_tasks(void);

bool obs_video_free_graphics_present(void);
void obs_video_free_graphics_enter(void);
void obs_video_free_graphics_destroy_texture(void);
void obs_video_free_graphics_destroy_sampler(void);
void obs_video_free_graphics_destroy_effects(void);
void obs_video_free_graphics_leave(void);
void obs_video_free_graphics_destroy(void);

void obs_free_video_mix(struct obs_core_video_mix *video)
{
	if (obs_video_free_mix_has_video(video)) {
		obs_video_free_mix_close_video(video);

		obs_video_free_mix_render_textures(video);

		obs_video_free_mix_free_buffers(video);

		obs_video_free_mix_reset_encoder_state(video);
	}
	obs_video_free_mix_free(video);
}

void obs_free_video(void)
{
	obs_video_free_mixes_lock();
	size_t num_views = 0;
	for (size_t i = 0; i < obs_video_free_mixes_count(); i++) {
		struct obs_core_video_mix *video = obs_video_free_mixes_at(i);
		if (video && obs_video_free_mix_has_view(video))
			num_views++;
		obs_free_video_mix(video);
		obs_video_free_mixes_clear(i);
	}
	obs_video_free_mixes_da_free();
	if (num_views > 0)
		obs_video_free_log_remaining_views(num_views);
	obs_video_free_mixes_unlock();

	for (size_t i = 0; i < obs_video_free_ready_group_count(); i++) {
		obs_video_free_ready_group_release(i);
	}
	obs_video_free_ready_groups_free();
	obs_video_free_tasks();
}

void obs_free_graphics(void)
{
	if (obs_video_free_graphics_present()) {
		obs_video_free_graphics_enter();

		obs_video_free_graphics_destroy_texture();

		obs_video_free_graphics_destroy_sampler();

		obs_video_free_graphics_destroy_effects();

		obs_video_free_graphics_leave();

		obs_video_free_graphics_destroy();
	}
}
