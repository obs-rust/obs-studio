#include "libobs/build/libobs.pch.h"

/* obs_source_get_color_space(), moved out of obs-source.c.h. A filter's chain
 * stays alive during the query (#8352); the rest is verbatim. The
 * Rust port (obs-source get_color_space, #5724) exports the symbol; this
 * copy builds only in the reference-only group and the Tier 3 oracle. */

/* Original private helper, retained for the standalone C reference/oracle. */
static inline bool data_valid(const struct obs_source *source, const char *f)
{
	return obs_source_valid(source, f) && source->context.data;
}

static enum gs_color_space ask_color_space(obs_source_t *source, size_t count,
					   const enum gs_color_space *preferred_spaces)
{
	if (!data_valid(source, "obs_source_get_color_space"))
		return GS_CS_SRGB;

	const struct obs_source_color_space_node node = {
		.type = (int)source->info.type,
		.output_flags = source->info.output_flags,
		.has_data = source->context.data != NULL,
		.enabled = source->enabled,
		.has_filter_parent = obs_filter_link_load(&source->filter_parent) != NULL,
		.has_filter_target = obs_filter_link_load(&source->filter_target) != NULL,
	};

	switch (obs_source_color_space_route(node)) {
	case OBS_SOURCE_COLOR_SPACE_ASK_PARENT:
		return ask_color_space(obs_filter_link_load(&source->filter_parent), count, preferred_spaces);
	case OBS_SOURCE_COLOR_SPACE_ASK_TARGET:
		return ask_color_space(obs_filter_link_load(&source->filter_target), count, preferred_spaces);
	case OBS_SOURCE_COLOR_SPACE_ASYNC_PICK: {
		const enum gs_color_space video_space = convert_video_space(source->async_format, source->async_trc);
		return (enum gs_color_space)obs_source_color_space_pick((int)video_space, count,
									(const int *)preferred_spaces);
	}
	case OBS_SOURCE_COLOR_SPACE_CALLBACK:
		break;
	}

	assert(source->context.data);
	return source->info.video_get_color_space
		       ? source->info.video_get_color_space(source->context.data, count, preferred_spaces)
		       : GS_CS_SRGB;
}

enum gs_color_space obs_source_get_color_space(obs_source_t *source, size_t count,
					       const enum gs_color_space *preferred_spaces)
{
	obs_source_t *parent = source && source->info.type == OBS_SOURCE_TYPE_FILTER
				       ? obs_filter_link_load(&source->filter_parent)
				       : NULL;
	if (!parent)
		return ask_color_space(source, count, preferred_spaces);

	/* A filter that leaves the list during the query stays alive until its
	 * end. */
	pthread_mutex_lock(&parent->filter_mutex);
	const struct obs_source_filter_walk walk = obs_source_filter_walk_begin(parent);
	pthread_mutex_unlock(&parent->filter_mutex);
	const enum gs_color_space space = ask_color_space(source, count, preferred_spaces);
	obs_source_filter_walk_end(parent, walk);
	return space;
}
