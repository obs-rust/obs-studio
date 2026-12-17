#include "libobs/build/libobs.pch.h"

/* The core group's obs_init_gpu_conversion() and obs_init_textures() (#6462),
 * which the original calls as well but this translation unit cannot see. */
bool obs_init_gpu_conversion(struct obs_core_video_mix *video);
bool obs_init_textures(struct obs_core_video_mix *video);

/* The C reference's obs_init_video_mix() calls obs.c.h's static
 * obs_free_render_textures(), which it cannot see outside that translation
 * unit: this definition forwards to the core group's adapter of the same step
 * (#7097). The hybrid's Rust shim calls that adapter directly. */
void obs_video_free_mix_render_textures(struct obs_core_video_mix *video);

static void obs_free_render_textures(struct obs_core_video_mix *video)
{
	obs_video_free_mix_render_textures(video);
}
