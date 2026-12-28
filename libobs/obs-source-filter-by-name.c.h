#include "libobs/build/libobs.pch.h"

/* obs_source_get_filter_by_name(), the by-name lookup in a source's filter
 * list. Moved verbatim out of obs-source.c.h (#5605); it is declared in
 * obs.h with EXPORT. The walk, the name comparison and the reference taken
 * on the first match are in the obs-source crate
 * (obs-source::filter_by_name), over the field adapters of
 * obs-source-filter-by-name-fields.c.h. */

obs_source_t *obs_source_get_filter_by_name(obs_source_t *source, const char *name)
{
	obs_source_t *filter = NULL;

	if (!obs_source_valid(source, "obs_source_get_filter_by_name"))
		return NULL;
	if (!obs_ptr_valid(name, "obs_source_get_filter_by_name"))
		return NULL;

	pthread_mutex_lock(&source->filter_mutex);

	for (size_t i = 0; i < source->filters.num; i++) {
		struct obs_source *cur_filter = source->filters.array[i];
		/* A private filter created without a name has none to match
		 * (#6485). */
		const char *cur_name = obs_context_name_load(&cur_filter->context);
		if (cur_name && strcmp(cur_name, name) == 0) {
			filter = obs_source_get_ref(cur_filter);
			break;
		}
	}

	pthread_mutex_unlock(&source->filter_mutex);

	return filter;
}
