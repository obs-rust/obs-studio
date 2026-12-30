#include "libobs/build/libobs.pch.h"

/* The filter list for the obs-source shims (#7703), one step each. The caller
 * keeps the source alive, and reads the list only between lock and unlock, at
 * indexes below a count read under the lock. */
void obs_source_filters_lock(obs_source_t *source)
{
	pthread_mutex_lock(&source->filter_mutex);
}

void obs_source_filters_unlock(obs_source_t *source)
{
	pthread_mutex_unlock(&source->filter_mutex);
}

size_t obs_source_filters_count(const obs_source_t *source)
{
	return source->filters.num;
}

obs_source_t *obs_source_filters_at(const obs_source_t *source, size_t index)
{
	return source->filters.array[index];
}
