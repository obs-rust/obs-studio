#include "libobs/build/libobs.pch.h"

/* Whether the list has the filter at this index again further down, which only
 * a restore of two filters with one name does. */
static bool listed_later(const obs_source_t *source, size_t index)
{
	for (size_t i = index + 1; i < source->filters.num; i++) {
		if (source->filters.array[i] == source->filters.array[index])
			return true;
	}
	return false;
}

/* reorder_filter_targets(), from obs-source.c.h (#6021). Its callers,
 * set_filter_index() and move_filter_dir(), hold filter_mutex. A size query
 * follows the targets without it (#7921), so they are written from the last
 * filter to the first: then no step makes a circle, and a query always gets to
 * the source. A filter listed twice keeps the target of its last place. */
void reorder_filter_targets(obs_source_t *source)
{
	for (size_t i = source->filters.num; i-- > 0;) {
		if (listed_later(source, i))
			continue;
		obs_source_t *next_filter = obs_source_filter_chain_target_of(i, source->filters.num) ==
							    OBS_SOURCE_FILTER_CHAIN_TARGET_SOURCE
						    ? source
						    : source->filters.array[i + 1];

		obs_filter_link_store(&source->filters.array[i]->filter_target, next_filter);
	}
}
