#include "libobs/build/libobs.pch.h"

/* What obs_source_get_filter_by_name() reads of a source (the obs-source
 * shim). The caller rejects NULL, keeps the source alive, and reads the
 * list only between lock and unlock, at indexes below a count read under
 * the lock; each call is one read. */
void obs_source_filter_by_name_lock(obs_source_t *source);
void obs_source_filter_by_name_lock(obs_source_t *source)
{
	pthread_mutex_lock(&source->filter_mutex);
}

size_t obs_source_filter_by_name_count(const obs_source_t *source);
size_t obs_source_filter_by_name_count(const obs_source_t *source)
{
	return source->filters.num;
}

obs_source_t *obs_source_filter_by_name_at(const obs_source_t *source, size_t index);
obs_source_t *obs_source_filter_by_name_at(const obs_source_t *source, size_t index)
{
	return source->filters.array[index];
}

const char *obs_source_filter_by_name_name(const obs_source_t *filter);
const char *obs_source_filter_by_name_name(const obs_source_t *filter)
{
	return obs_context_name_load(&filter->context);
}

obs_source_t *obs_source_filter_by_name_ref(obs_source_t *filter);
obs_source_t *obs_source_filter_by_name_ref(obs_source_t *filter)
{
	return obs_source_get_ref(filter);
}

void obs_source_filter_by_name_unlock(obs_source_t *source);
void obs_source_filter_by_name_unlock(obs_source_t *source)
{
	pthread_mutex_unlock(&source->filter_mutex);
}
