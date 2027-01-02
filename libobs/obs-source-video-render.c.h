#include "libobs/build/libobs.pch.h"

/* obs_source_video_render() (EXPORT: every scene item, projector, preview
 * and filter target draws a source through it) and its steps,
 * source_render_video(), source_draw_route() and get_type_format() (debug
 * markers only), moved verbatim out of obs-source.c.h (#5962). Every route
 * decision is in obs-source-render-route.c; this keeps the reference
 * bracket, the source's fields and the draws.
 *
 * obs-source.c.h's filter and main draws are static there; this extraction
 * reaches them through their hidden wrappers (no EXPORT), under the original
 * names, scoped to this file. deinterlacing_enabled() is a file-local copy of
 * obs-source.c.h's. The async update and draw are declared in obs-source.c.h
 * (no EXPORT), which comes later in the group. */
void obs_source_update_async_video(obs_source_t *source);
void obs_source_render_async_video(obs_source_t *source);
void obs_source_video_render_render_filters(obs_source_t *source);
void obs_source_video_render_main_render(obs_source_t *source);
#define obs_source_render_filters obs_source_video_render_render_filters
#define obs_source_main_render obs_source_video_render_main_render

static inline bool video_render_deinterlacing_enabled(const struct obs_source *source)
{
	return os_atomic_load_long(&source->deinterlace_mode) != OBS_DEINTERLACE_MODE_DISABLE;
}
#define deinterlacing_enabled video_render_deinterlacing_enabled

#if GS_USE_DEBUG_MARKERS
static const char *get_type_format(enum obs_source_type type)
{
	switch (type) {
	case OBS_SOURCE_TYPE_INPUT:
		return "Input: %s";
	case OBS_SOURCE_TYPE_FILTER:
		return "Filter: %s";
	case OBS_SOURCE_TYPE_TRANSITION:
		return "Transition: %s";
	case OBS_SOURCE_TYPE_SCENE:
		return "Scene: %s";
	default:
		return "[Unknown]: %s";
	}
}
#endif

/* The draw of source_render_video(): each READ_ step reads one value, in the
 * old order, and only when the route asks for it. */
static inline enum obs_source_render_route_draw source_draw_route(obs_source_t *source)
{
	enum obs_source_render_route_draw route = obs_source_render_route_draw(obs_source_has_filters(source));

	if (route == OBS_SOURCE_RENDER_ROUTE_DRAW_READ_RENDERING_FILTER)
		route = obs_source_render_route_draw_next(route, source->rendering_filter);
	if (route == OBS_SOURCE_RENDER_ROUTE_DRAW_READ_VIDEO_RENDER)
		route = obs_source_render_route_draw_next(route, source->info.video_render != NULL);
	if (route == OBS_SOURCE_RENDER_ROUTE_DRAW_READ_FILTER_TARGET)
		route = obs_source_render_route_draw_next(route, obs_filter_link_load(&source->filter_target) != NULL);
	if (route == OBS_SOURCE_RENDER_ROUTE_DRAW_READ_DEINTERLACING)
		route = obs_source_render_route_draw_next(route, deinterlacing_enabled(source));

	return route;
}

static void source_render_video(obs_source_t *source)
{
	int type = (int)source->info.type;
	uint32_t flags = obs_source_render_route_video_reads_flags(type) ? source->info.output_flags : 0;

	if (obs_source_render_route_video_none(type, flags)) {
		if (obs_filter_link_load(&source->filter_parent))
			obs_source_skip_video_filter(source);
		return;
	}

	/* the async check reads the type and the flags again, as before */
	type = (int)source->info.type;
	flags = obs_source_render_route_async_reads_flags(type) ? source->info.output_flags : 0;
	if (obs_source_render_route_async_update(type, flags,
						 obs_source_render_route_async_reads_rendering_filter(type, flags) &&
							 source->rendering_filter)) {
		if (deinterlacing_enabled(source))
			deinterlace_update_async_video(source);
		obs_source_update_async_video(source);
	}

	const bool has_data = source->context.data != NULL;
	if (obs_source_render_route_inactive(has_data,
					     obs_source_render_route_reads_enabled(has_data) && source->enabled)) {
		if (obs_filter_link_load(&source->filter_parent))
			obs_source_skip_video_filter(source);
		return;
	}

	GS_DEBUG_MARKER_BEGIN_FORMAT(GS_DEBUG_COLOR_SOURCE, get_type_format(source->info.type),
				     obs_source_get_name(source));

	switch (source_draw_route(source)) {
	case OBS_SOURCE_RENDER_ROUTE_DRAW_FILTERS:
		obs_source_render_filters(source);
		break;
	case OBS_SOURCE_RENDER_ROUTE_DRAW_MAIN:
		obs_source_main_render(source);
		break;
	case OBS_SOURCE_RENDER_ROUTE_DRAW_TARGET: {
		/* another thread may remove the target while it is drawn */
		obs_source_t *target = obs_filter_get_target_ref(source);
		if (target) {
			source_render_video(target);
			obs_source_release(target);
		}
		break;
	}
	case OBS_SOURCE_RENDER_ROUTE_DRAW_DEINTERLACE:
		deinterlace_render(source);
		break;
	case OBS_SOURCE_RENDER_ROUTE_DRAW_ASYNC:
		obs_source_render_async_video(source);
		break;
	case OBS_SOURCE_RENDER_ROUTE_DRAW_DEFAULT:
	case OBS_SOURCE_RENDER_ROUTE_DRAW_READ_RENDERING_FILTER:
	case OBS_SOURCE_RENDER_ROUTE_DRAW_READ_VIDEO_RENDER:
	case OBS_SOURCE_RENDER_ROUTE_DRAW_READ_FILTER_TARGET:
	case OBS_SOURCE_RENDER_ROUTE_DRAW_READ_DEINTERLACING:
	case OBS_SOURCE_RENDER_ROUTE_DRAW_READ_TARGET_VIDEO_RENDER:
	case OBS_SOURCE_RENDER_ROUTE_DRAW_READ_TARGET_DEINTERLACING:
		/* not a draw of source_render_video() */
		break;
	}

	GS_DEBUG_MARKER_END();
}

void obs_source_video_render(obs_source_t *source)
{
	if (!obs_source_valid(source, "obs_source_video_render"))
		return;

	source = obs_source_get_ref(source);
	if (source) {
		source_render_video(source);
		obs_source_release(source);
	}
}

#undef deinterlacing_enabled
#undef obs_source_main_render
#undef obs_source_render_filters
