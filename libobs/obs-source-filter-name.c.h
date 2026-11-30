#include "libobs/build/libobs.pch.h"

/* get_new_filter_name() and filter_compatible(), the free name and the
 * compatibility check of a filter copy (obs_source_copy_filters(),
 * obs_source_copy_single_filter(), obs_source_duplicate_filters()) and of
 * obs_source_filter_add(). Moved verbatim out of obs-source.c.h (#5978);
 * both are declared in obs-internal.h without EXPORT. Every decision is in
 * obs-source-duplicate.c (the number tried next) and
 * obs-source-filter-chain.c (the flags check); this keeps the by-name
 * lookups, their releases, the name building and the field reads. */

char *get_new_filter_name(obs_source_t *dst, const char *name)
{
	struct dstr new_name = {0};
	int inc = 0;

	dstr_copy(&new_name, name);

	for (;;) {
		obs_source_t *existing_filter = obs_source_get_filter_by_name(dst, new_name.array);
		if (!existing_filter)
			break;

		obs_source_release(existing_filter);

		dstr_printf(&new_name, "%s %d", name, obs_source_duplicate_filter_number(++inc));
	}

	return new_name.array;
}

bool filter_compatible(obs_source_t *source, obs_source_t *filter)
{
	return obs_source_filter_chain_compatible(source->info.output_flags, filter->info.output_flags);
}
