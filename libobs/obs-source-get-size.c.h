#include "libobs/build/libobs.pch.h"

/* obs-source.c.h's data_valid() is static there; this extraction keeps its
 * one-line body under its own name, mapped onto the original name and
 * scoped to this file, so the bodies stay verbatim and the file also builds
 * in a translation unit of its own. */
static inline bool obs_source_get_size_data_valid(const struct obs_source *source, const char *f)
{
	return obs_source_valid(source, f) && source->context.data;
}
#define data_valid obs_source_get_size_data_valid

/* How often a filter that left the list, or a new first one, makes the
 * query ask again. */
#define SIZE_QUERIES 4

static const obs_source_t *first_filter_except(const obs_source_t *source, const obs_source_t *skip)
{
	for (size_t i = 0; i < source->filters.num; i++) {
		if (source->filters.array[i] != skip)
			return source->filters.array[i];
	}
	return NULL;
}

/* The size of a source that is not a filter. The plugin is asked without
 * filter_mutex (#7921). A filter that has lost its target meanwhile answers 0,
 * so a changed list is asked again; after SIZE_QUERIES times, without the
 * filter asked last. */
static uint32_t ask_size(obs_source_t *source, uint32_t (*base_size)(const obs_source_t *))
{
	const obs_source_t *skip = NULL;

	for (int query = 0;; query++) {
		const obs_source_t *start = NULL;

		pthread_mutex_lock(&source->filter_mutex);
		if (obs_source_size_entry((int)source->info.type, source->filters.num != 0) ==
		    OBS_SOURCE_SIZE_ENTRY_FIRST_FILTER)
			start = first_filter_except(source, query == SIZE_QUERIES ? skip : NULL);
		if (!start) {
			pthread_mutex_unlock(&source->filter_mutex);
			return base_size(source);
		}
		const struct obs_source_filter_walk walk = obs_source_filter_walk_begin(source);
		pthread_mutex_unlock(&source->filter_mutex);

		const uint32_t size = base_size(start);
		if (!obs_source_filter_walk_end(source, walk) || query == SIZE_QUERIES)
			return size;
		skip = start;
	}
}

uint32_t obs_source_get_width(obs_source_t *source)
{
	if (!data_valid(source, "obs_source_get_width"))
		return 0;

	/* a filter starts at itself (obs_source_size_entry()) and takes no
	 * lock: its filter_mutex guards filters it never reads */
	return (source->info.type != OBS_SOURCE_TYPE_FILTER) ? ask_size(source, obs_source_base_width)
							     : obs_source_base_width(source);
}

uint32_t obs_source_get_height(obs_source_t *source)
{
	if (!data_valid(source, "obs_source_get_height"))
		return 0;

	/* as obs_source_get_width() */
	return (source->info.type != OBS_SOURCE_TYPE_FILTER) ? ask_size(source, obs_source_base_height)
							     : obs_source_base_height(source);
}

#undef data_valid
#undef SIZE_QUERIES
