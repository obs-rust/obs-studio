/* The production adapters of the Rust owner of the audio source list
 * (libobs/obs-source-audio-list-fields.c.h, #7708), compiled here once for
 * every test binary, over the stand-in core of the oracle that runs. */
#include "source_audio_list.h"

static THREAD_LOCAL struct obs_core *al_core;
static THREAD_LOCAL const struct oracle_audio_list_hooks *al_hooks;

void oracle_audio_list_set(struct obs_core *core, const struct oracle_audio_list_hooks *hooks)
{
	al_core = core;
	al_hooks = hooks;
}

static int al_lock(pthread_mutex_t *mutex)
{
	return al_hooks ? al_hooks->lock(mutex) : pthread_mutex_lock(mutex);
}

static int al_unlock(pthread_mutex_t *mutex)
{
	return al_hooks ? al_hooks->unlock(mutex) : pthread_mutex_unlock(mutex);
}

#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock al_lock
#define pthread_mutex_unlock al_unlock
#define obs al_core
#include "source_audio_list_fields.inc"
