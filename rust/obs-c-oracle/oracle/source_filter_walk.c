/* Tier 3: the walks over a source's filters of the C reference
 * (libobs/obs-source-filter-walk.c.h), renamed oracle_*, and the production
 * adapters the Rust shim goes through (obs-source-filter-walk-fields.c.h,
 * defined once, here), over a real source with a real filter list, real
 * reference counts and an error-checking filter_mutex. Both sides use the
 * same obs_source_get_ref() and obs_source_release(). The destruction queue is
 * a recording stand-in: it notes the filter and gives its reference back. */
#define _NO_CRT_STDIO_INLINE
#include <stdlib.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define FW_FILTERS 4
#define FW_QUEUED 16

struct fw_fixture {
	struct obs_source source;
	struct obs_source filters[FW_FILTERS];
	struct obs_weak_object controls[FW_FILTERS + 1];
	long queued[FW_QUEUED];
	size_t queued_count;
	/* the queue was asked while filter_mutex was held */
	bool queued_locked;
};

static _Thread_local struct fw_fixture *fw_current;

/* Another fixture on this thread whose sources have real controls. */
static _Thread_local bool fw_real_refs;
void oracle_filter_walk_real_refs(bool real);
void oracle_filter_walk_real_refs(bool real)
{
	fw_real_refs = real;
}

/* Asked by oracle/source_refs.c, which holds the adapters of the reference
 * counts. */
bool oracle_filter_walk_selected(void);
bool oracle_filter_walk_selected(void)
{
	return fw_current != NULL || fw_real_refs;
}

static bool fw_locked(struct fw_fixture *f)
{
	if (pthread_mutex_trylock(&f->source.filter_mutex) != 0)
		return true;
	pthread_mutex_unlock(&f->source.filter_mutex);
	return false;
}

static bool fw_queue_task(obs_source_t *filter)
{
	struct fw_fixture *f = fw_current;
	if (f->queued_count < FW_QUEUED)
		f->queued[f->queued_count] = (long)(filter - f->filters);
	f->queued_count++;
	f->queued_locked = f->queued_locked || fw_locked(f);
	obs_source_release(filter);
	return true;
}

#define obs_source_filter_walk_begin oracle_obs_source_filter_walk_begin
#define obs_source_filter_walk_end oracle_obs_source_filter_walk_end
#define obs_source_filter_left oracle_obs_source_filter_left
#define obs_source_filter_release oracle_obs_source_filter_release
#define obs_source_filter_walks_free oracle_obs_source_filter_walks_free
struct obs_source_filter_walk obs_source_filter_walk_begin(obs_source_t *source);
bool obs_source_filter_walk_end(obs_source_t *source, struct obs_source_filter_walk walk);
void obs_source_filter_left(obs_source_t *source);
void obs_source_filter_release(obs_source_t *source, obs_source_t *filter);
void obs_source_filter_walks_free(obs_source_t *source);
#include "source-filter-walk.inc"
#undef obs_source_filter_walk_begin
#undef obs_source_filter_walk_end
#undef obs_source_filter_left
#undef obs_source_filter_release
#undef obs_source_filter_walks_free

#define os_task_queue_queue_task(queue, task, param) fw_queue_task(param)
#include "source_filter_walk_fields.inc"
#undef os_task_queue_queue_task

/* A source without filters. Every reference count starts at 100, so no
 * release here is the last one. NULL when it could not be built. */
struct fw_fixture *oracle_filter_walk_new(void);
struct fw_fixture *oracle_filter_walk_new(void)
{
	struct fw_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		return NULL;
	for (size_t i = 0; i <= FW_FILTERS; i++) {
		struct obs_source *s = i < FW_FILTERS ? &f->filters[i] : &f->source;
		f->controls[i].ref.refs = 100;
		f->controls[i].ref.weak_refs = 1;
		f->controls[i].object = (obs_object_t *)&s->context;
		s->context.control = &f->controls[i];
	}

	pthread_mutexattr_t attr;
	if (pthread_mutexattr_init(&attr) != 0) {
		free(f);
		return NULL;
	}
	pthread_mutexattr_settype(&attr, PTHREAD_MUTEX_ERRORCHECK);
	const bool ready = pthread_mutex_init(&f->source.filter_mutex, &attr) == 0;
	pthread_mutexattr_destroy(&attr);
	if (!ready) {
		free(f);
		return NULL;
	}
	return f;
}

/* Every later call on this thread uses `f`. */
obs_source_t *oracle_filter_walk_select(struct fw_fixture *f);
obs_source_t *oracle_filter_walk_select(struct fw_fixture *f)
{
	fw_current = f;
	return &f->source;
}

void oracle_filter_walk_lock(struct fw_fixture *f, bool lock);
void oracle_filter_walk_lock(struct fw_fixture *f, bool lock)
{
	if (lock)
		pthread_mutex_lock(&f->source.filter_mutex);
	else
		pthread_mutex_unlock(&f->source.filter_mutex);
}

/* Puts a filter at the front of the list, with a reference; false when it is
 * listed. With the lock held. */
bool oracle_filter_walk_insert(struct fw_fixture *f, size_t index);
bool oracle_filter_walk_insert(struct fw_fixture *f, size_t index)
{
	obs_source_t *filter = &f->filters[index];
	if (da_find(f->source.filters, &filter, 0) != DARRAY_INVALID)
		return false;
	filter = obs_source_get_ref(filter);
	da_insert(f->source.filters, 0, &filter);
	return true;
}

/* Takes a filter out of the list and returns it, still with the list's
 * reference; NULL when it is not listed. With the lock held. */
obs_source_t *oracle_filter_walk_take(struct fw_fixture *f, size_t index);
obs_source_t *oracle_filter_walk_take(struct fw_fixture *f, size_t index)
{
	obs_source_t *filter = &f->filters[index];
	const size_t at = da_find(f->source.filters, &filter, 0);
	if (at == DARRAY_INVALID)
		return NULL;
	da_erase(f->source.filters, at);
	return filter;
}

/* The references of each filter and of the source, then what the queue got:
 * how many, which, and whether the lock was held at one of them. */
#define FW_SEEN (FW_FILTERS + 1 + 1 + FW_QUEUED + 1 + 1)
void oracle_filter_walk_seen(struct fw_fixture *f, long *out, size_t count);
void oracle_filter_walk_seen(struct fw_fixture *f, long *out, size_t count)
{
	if (count != FW_SEEN)
		abort();
	for (size_t i = 0; i <= FW_FILTERS; i++)
		*out++ = os_atomic_load_long(&f->controls[i].ref.refs);
	*out++ = (long)f->queued_count;
	for (size_t i = 0; i < FW_QUEUED; i++)
		*out++ = f->queued[i];
	*out++ = f->queued_locked;
	*out = fw_locked(f);
}

/* After the side has freed its walks; whether it left the slot NULL. */
bool oracle_filter_walk_free(struct fw_fixture *f);
bool oracle_filter_walk_free(struct fw_fixture *f)
{
	const bool cleared = f->source.filter_walk_state == NULL;
	fw_current = NULL;
	da_free(f->source.filters);
	pthread_mutex_destroy(&f->source.filter_mutex);
	free(f);
	return cleared;
}
