/* The production adapters of the Rust owner of a pause record
 * (libobs/obs-pause-record-fields.c.h, #7706), compiled here once for every test
 * binary, and a test record that C fills and reads. */
#include "pause_record.h"
#include <stdlib.h>

static THREAD_LOCAL const struct oracle_pause_record_hooks *pr_hooks;

void oracle_pause_record_set(const struct oracle_pause_record_hooks *hooks)
{
	pr_hooks = hooks;
}

static int pr_lock(pthread_mutex_t *mutex)
{
	return pr_hooks ? pr_hooks->lock(mutex) : pthread_mutex_lock(mutex);
}

static int pr_unlock(pthread_mutex_t *mutex)
{
	return pr_hooks ? pr_hooks->unlock(mutex) : pthread_mutex_unlock(mutex);
}

void *oracle_pause_record_owner_new(bool output);
void oracle_pause_record_owner_delete(void *owner, bool output);
struct pause_data *oracle_pause_record_in(void *owner, bool output);
void oracle_pause_record_values(struct pause_data *pause, uint64_t *values, bool write);
bool oracle_pause_record_is_locked(struct pause_data *pause);

/* An output or an encoder with an initialized pause mutex. */
void *oracle_pause_record_owner_new(bool output)
{
	void *owner = calloc(1, output ? sizeof(struct obs_output) : sizeof(struct obs_encoder));
	if (!owner || pthread_mutex_init(&oracle_pause_record_in(owner, output)->mutex, NULL) != 0)
		abort();
	return owner;
}

void oracle_pause_record_owner_delete(void *owner, bool output)
{
	pthread_mutex_destroy(&oracle_pause_record_in(owner, output)->mutex);
	free(owner);
}

struct pause_data *oracle_pause_record_in(void *owner, bool output)
{
	return output ? &((struct obs_output *)owner)->pause : &((struct obs_encoder *)owner)->pause;
}

/* last_video_ts, ts_start, ts_end, ts_offset; `write` stores the values,
 * otherwise they are read. */
void oracle_pause_record_values(struct pause_data *pause, uint64_t *values, bool write)
{
	uint64_t *fields[4] = {&pause->last_video_ts, &pause->ts_start, &pause->ts_end, &pause->ts_offset};
	for (size_t i = 0; i < 4; i++) {
		if (write)
			*fields[i] = values[i];
		else
			values[i] = *fields[i];
	}
}

/* Whether a thread holds the mutex. Call it from a thread that does not. */
bool oracle_pause_record_is_locked(struct pause_data *pause)
{
	if (pthread_mutex_trylock(&pause->mutex) != 0)
		return true;
	pthread_mutex_unlock(&pause->mutex);
	return false;
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock pr_lock
#define pthread_mutex_unlock pr_unlock
#include "pause_record_fields.inc"
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
