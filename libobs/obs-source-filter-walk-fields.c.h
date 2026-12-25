#include "libobs/build/libobs.pch.h"

/* Calls into a source's filters without its filter_mutex (#7921); what they
 * promise is with their declarations in obs-internal.h. */
static const obs_source_t *first_filter(const obs_source_t *source)
{
	return source->filters.num ? source->filters.array[0] : NULL;
}

struct obs_source_filter_walk obs_source_filter_walk_begin(obs_source_t *source)
{
	source->filter_walks++;
	return (struct obs_source_filter_walk){obs_source_get_ref(source), first_filter(source),
					       source->filter_changes};
}

bool obs_source_filter_walk_end(obs_source_t *source, struct obs_source_filter_walk walk)
{
	DARRAY(obs_source_t *) parked;
	da_init(parked);

	pthread_mutex_lock(&source->filter_mutex);
	const bool changed = source->filter_changes != walk.changes || first_filter(source) != walk.first;
	if (--source->filter_walks == 0)
		da_move(parked, source->parked_filters);
	pthread_mutex_unlock(&source->filter_mutex);

	/* The last release of a filter takes locks and sends signals, and this
	 * thread may hold locks of its caller. */
	for (size_t i = 0; i < parked.num; i++)
		os_task_queue_queue_task(obs->destruction_task_thread, (os_task_t)obs_source_release, parked.array[i]);
	da_free(parked);

	/* The caller owns a reference for the whole call, as for every call with
	 * a source, so this is not the last one. If a caller breaks that rule,
	 * the source is destroyed here, under the caller's locks, as by the
	 * caller's own release. A task per query would cost an allocation. */
	obs_source_release(walk.ref);
	return changed;
}

void obs_source_filter_release(obs_source_t *source, obs_source_t *filter)
{
	pthread_mutex_lock(&source->filter_mutex);
	const bool walked = source->filter_walks != 0;
	if (walked)
		da_push_back(source->parked_filters, &filter);
	pthread_mutex_unlock(&source->filter_mutex);

	if (!walked)
		obs_source_release(filter);
}
