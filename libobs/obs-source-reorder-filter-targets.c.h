#include "libobs/build/libobs.pch.h"

/* reorder_filter_targets(), moved verbatim from obs-source.c.h (#6021).
 * Its callers, set_filter_index() and move_filter_dir(), hold
 * filter_mutex. */
void reorder_filter_targets(obs_source_t *source)
{
	/* reorder filter targets, not the nicest way of dealing with things */
	for (size_t i = 0; i < source->filters.num; i++) {
		obs_source_t *next_filter = obs_source_filter_chain_target_of(i, source->filters.num) ==
							    OBS_SOURCE_FILTER_CHAIN_TARGET_SOURCE
						    ? source
						    : source->filters.array[i + 1];

		source->filters.array[i]->filter_target = next_filter;
	}
}
