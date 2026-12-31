#include "libobs/build/libobs.pch.h"

/* obs_source_render_filters() and obs_source_main_render(), the two draws
 * obs_source_video_render() makes (obs-source-video-render.c.h), and their
 * hidden wrappers (no EXPORT), moved verbatim out of obs-source.c.h (#5972).
 * Every decision is in obs-source-render-route.c; this keeps the lock, the
 * references, the source's fields and the draws. obs_source_main_render() is
 * also the main draw of obs_source_skip_video_filter(), which obs-source.c.h
 * reaches through obs_source_video_render_main_render().
 *
 * obs-source.c.h's source_render() is static there; this extraction reaches
 * it through its hidden wrapper (no EXPORT), under the original name, scoped
 * to this file. */
void obs_source_default_render_source_render(obs_source_t *source, gs_effect_t *effect);
#define source_render obs_source_default_render_source_render

static inline void obs_source_main_render(obs_source_t *source);

static inline void obs_source_render_filters(obs_source_t *source)
{
	obs_source_t *first_filter;

	/* The draw route read the count before this lock: the only filter may
	 * have been removed since, and the array still names it. Then the
	 * source has no filter to draw it, and draws itself (#7746). */
	pthread_mutex_lock(&source->filter_mutex);
	if (!source->filters.num) {
		pthread_mutex_unlock(&source->filter_mutex);
		obs_source_main_render(source);
		return;
	}
	first_filter = obs_source_get_ref(source->filters.array[0]);
	pthread_mutex_unlock(&source->filter_mutex);

	source->rendering_filter = true;
	obs_source_video_render(first_filter);
	source->rendering_filter = false;

	obs_source_release(first_filter);
}

static inline void obs_source_main_render(obs_source_t *source)
{
	uint32_t flags = source->info.output_flags;
	bool custom_draw = obs_source_render_route_main_custom_draw(flags);
	bool srgb_aware = obs_source_render_route_main_srgb_aware(flags);
	const bool has_filter_parent = obs_filter_link_load(&source->filter_parent) != NULL;
	bool default_effect = obs_source_render_route_main_default_effect(
		flags, has_filter_parent,
		obs_source_render_route_main_reads_filters(has_filter_parent) && obs_source_has_filters(source));
	bool previous_srgb = false;

	if (!srgb_aware) {
		previous_srgb = gs_get_linear_srgb();
		gs_set_linear_srgb(false);
	}

	if (default_effect) {
		obs_source_default_render(source);
	} else if (source->context.data) {
		source_render(source, custom_draw ? NULL : gs_get_effect());
	}

	if (!srgb_aware)
		gs_set_linear_srgb(previous_srgb);
}

/* The static draws obs_source_video_render() makes
 * (obs-source-video-render.c.h). Hidden: no EXPORT. obs_source_video_render()
 * and its source_render_video(), source_draw_route() and get_type_format()
 * steps are there (#5962). */
void obs_source_video_render_render_filters(obs_source_t *source);
void obs_source_video_render_render_filters(obs_source_t *source)
{
	obs_source_render_filters(source);
}

void obs_source_video_render_main_render(obs_source_t *source);
void obs_source_video_render_main_render(obs_source_t *source)
{
	obs_source_main_render(source);
}

#undef source_render
