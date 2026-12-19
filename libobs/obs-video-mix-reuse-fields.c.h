#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust can_reuse_mix_texture() (#7283): the core's
 * mix list and each mix's view, render space, base size and atomic
 * texture_rendered flag. The list and the mix layout stay in C; Rust decides
 * the walk and the comparison. The C reference (obs-video-mix-reuse.c.h)
 * stays unmodified. */

size_t obs_video_mix_reuse_count(void);
size_t obs_video_mix_reuse_count(void)
{
	return obs->video.mixes.num;
}

struct obs_core_video_mix *obs_video_mix_reuse_at(size_t index);
struct obs_core_video_mix *obs_video_mix_reuse_at(size_t index)
{
	return obs->video.mixes.array[index];
}

uintptr_t obs_video_mix_reuse_view(const struct obs_core_video_mix *mix);
uintptr_t obs_video_mix_reuse_view(const struct obs_core_video_mix *mix)
{
	return (uintptr_t)mix->view;
}

int obs_video_mix_reuse_render_space(const struct obs_core_video_mix *mix);
int obs_video_mix_reuse_render_space(const struct obs_core_video_mix *mix)
{
	return (int)mix->render_space;
}

uint32_t obs_video_mix_reuse_base_width(const struct obs_core_video_mix *mix);
uint32_t obs_video_mix_reuse_base_width(const struct obs_core_video_mix *mix)
{
	return mix->ovi.base_width;
}

uint32_t obs_video_mix_reuse_base_height(const struct obs_core_video_mix *mix);
uint32_t obs_video_mix_reuse_base_height(const struct obs_core_video_mix *mix)
{
	return mix->ovi.base_height;
}

bool obs_video_mix_reuse_rendered(const struct obs_core_video_mix *mix);
bool obs_video_mix_reuse_rendered(const struct obs_core_video_mix *mix)
{
	return os_atomic_load_bool(&mix->texture_rendered);
}
