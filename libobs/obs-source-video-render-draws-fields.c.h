#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust obs_source_render_filters() and
 * obs_source_main_render() (obs-source::ffi::source_video_render_draws,
 * #5972; exported as their hidden wrappers
 * obs_source_video_render_render_filters() and
 * obs_source_video_render_main_render(), no EXPORT), each one access of
 * obs-source-video-render-draws.c.h: filter_mutex, filters.array[0], the
 * reference and its release, rendering_filter, obs_source_video_render(),
 * info.output_flags, filter_parent, filters.num, the linear sRGB flag,
 * obs_source_default_render(), context.data, the current effect and
 * source_render(). source_render() is static in obs-source.c.h and reached
 * through its hidden wrapper, declared there, later in the group. Rust
 * decides what runs, and in what order. Like the C, nothing checks the
 * source: the render passes a live one, inside the graphics context. */

void obs_source_default_render_source_render(obs_source_t *source, gs_effect_t *effect);

void obs_source_video_render_draws_lock(obs_source_t *source);
void obs_source_video_render_draws_lock(obs_source_t *source)
{
	pthread_mutex_lock(&source->filter_mutex);
}

obs_source_t *obs_source_video_render_draws_first_filter(const obs_source_t *source);
obs_source_t *obs_source_video_render_draws_first_filter(const obs_source_t *source)
{
	/* The caller saw a filter before it took filter_mutex; when the only one
	 * was removed meanwhile, the array still names it (#7746). */
	return source->filters.num ? source->filters.array[0] : NULL;
}

obs_source_t *obs_source_video_render_draws_get_ref(obs_source_t *source);
obs_source_t *obs_source_video_render_draws_get_ref(obs_source_t *source)
{
	return obs_source_get_ref(source);
}

void obs_source_video_render_draws_unlock(obs_source_t *source);
void obs_source_video_render_draws_unlock(obs_source_t *source)
{
	pthread_mutex_unlock(&source->filter_mutex);
}

void obs_source_video_render_draws_set_rendering_filter(obs_source_t *source, bool rendering);
void obs_source_video_render_draws_set_rendering_filter(obs_source_t *source, bool rendering)
{
	source->rendering_filter = rendering;
}

void obs_source_video_render_draws_video_render(obs_source_t *source);
void obs_source_video_render_draws_video_render(obs_source_t *source)
{
	obs_source_video_render(source);
}

void obs_source_video_render_draws_release(obs_source_t *source);
void obs_source_video_render_draws_release(obs_source_t *source)
{
	obs_source_release(source);
}

uint32_t obs_source_video_render_draws_flags(const obs_source_t *source);
uint32_t obs_source_video_render_draws_flags(const obs_source_t *source)
{
	return source->info.output_flags;
}

bool obs_source_video_render_draws_has_filter_parent(const obs_source_t *source);
bool obs_source_video_render_draws_has_filter_parent(const obs_source_t *source)
{
	return obs_filter_link_load(&source->filter_parent) != NULL;
}

bool obs_source_video_render_draws_has_filters(const obs_source_t *source);
bool obs_source_video_render_draws_has_filters(const obs_source_t *source)
{
	return obs_source_has_filters(source);
}

bool obs_source_video_render_draws_linear_srgb(void);
bool obs_source_video_render_draws_linear_srgb(void)
{
	return gs_get_linear_srgb();
}

void obs_source_video_render_draws_set_linear_srgb(bool linear_srgb);
void obs_source_video_render_draws_set_linear_srgb(bool linear_srgb)
{
	gs_set_linear_srgb(linear_srgb);
}

void obs_source_video_render_draws_default_render(obs_source_t *source);
void obs_source_video_render_draws_default_render(obs_source_t *source)
{
	obs_source_default_render(source);
}

bool obs_source_video_render_draws_has_data(const obs_source_t *source);
bool obs_source_video_render_draws_has_data(const obs_source_t *source)
{
	return source->context.data != NULL;
}

gs_effect_t *obs_source_video_render_draws_effect(void);
gs_effect_t *obs_source_video_render_draws_effect(void)
{
	return gs_get_effect();
}

void obs_source_video_render_draws_source_render(obs_source_t *source, gs_effect_t *effect);
void obs_source_video_render_draws_source_render(obs_source_t *source, gs_effect_t *effect)
{
	obs_source_default_render_source_render(source, effect);
}
