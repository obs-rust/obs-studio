#include "libobs/build/libobs.pch.h"

/* Calls into a source's filters without its filter_mutex (#7921), for the C
 * reference; what they promise is with their declarations in obs-internal.h.
 * The hybrid's are Rust (obs-source::ffi::source_filter_walk). */
struct filter_walks {
	/* the walks in progress */
	long active;
	/* goes up when a filter leaves the list */
	unsigned long changes;
	/* the filters that left the list during a walk, each with the
	 * reference the list held */
	DARRAY(obs_source_t *) parked;
};

static const obs_source_t *first_filter(const obs_source_t *source)
{
	return source->filters.num ? source->filters.array[0] : NULL;
}

struct obs_source_filter_walk obs_source_filter_walk_begin(obs_source_t *source)
{
	struct filter_walks *walks = source->filter_walk_state;
	if (!walks)
		source->filter_walk_state = walks = bzalloc(sizeof(*walks));

	walks->active++;
	return (struct obs_source_filter_walk){obs_source_get_ref(source), first_filter(source), walks->changes};
}

bool obs_source_filter_walk_end(obs_source_t *source, struct obs_source_filter_walk walk)
{
	DARRAY(obs_source_t *) parked;
	da_init(parked);

	pthread_mutex_lock(&source->filter_mutex);
	struct filter_walks *walks = source->filter_walk_state;
	const bool changed = walks->changes != walk.changes || first_filter(source) != walk.first;
	if (--walks->active == 0)
		da_move(parked, walks->parked);
	pthread_mutex_unlock(&source->filter_mutex);

	/* The last release of a filter takes locks and sends signals, and this
	 * thread may hold locks of its caller. */
	for (size_t i = 0; i < parked.num; i++)
		obs_source_filter_walk_release_later(parked.array[i]);
	da_free(parked);

	/* The caller owns a reference for the whole call, as for every call with
	 * a source, so this is not the last one. If a caller breaks that rule,
	 * the source is destroyed here, under the caller's locks, as by the
	 * caller's own release. A task per query would cost an allocation. */
	obs_source_release(walk.ref);
	return changed;
}

void obs_source_filter_left(obs_source_t *source)
{
	struct filter_walks *walks = source->filter_walk_state;
	if (walks)
		walks->changes++;
}

void obs_source_filter_release(obs_source_t *source, obs_source_t *filter)
{
	pthread_mutex_lock(&source->filter_mutex);
	struct filter_walks *walks = source->filter_walk_state;
	const bool walked = walks && walks->active != 0;
	if (walked)
		da_push_back(walks->parked, &filter);
	pthread_mutex_unlock(&source->filter_mutex);

	if (!walked)
		obs_source_release(filter);
}

void obs_source_filter_walks_free(obs_source_t *source)
{
	struct filter_walks *walks = source->filter_walk_state;
	if (walks)
		da_free(walks->parked);
	bfree(walks);
	source->filter_walk_state = NULL;
}
