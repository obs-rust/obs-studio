/* The production adapters of the Rust owner of a source's audio input buffers
 * (libobs/obs-source-audio-buffers-fields.c.h, #7708), compiled here once for
 * every test binary. In an object of its own: the oracles whose Rust side uses
 * the owner build their own test sources. */
#include "source_audio_buffers.h"

static THREAD_LOCAL const struct oracle_audio_buffers_hooks *ab_hooks;

void oracle_audio_buffers_set_hooks(const struct oracle_audio_buffers_hooks *hooks)
{
	ab_hooks = hooks;
}

static int ab_lock(pthread_mutex_t *mutex)
{
	return ab_hooks ? ab_hooks->lock(mutex) : pthread_mutex_lock(mutex);
}

static int ab_unlock(pthread_mutex_t *mutex)
{
	return ab_hooks ? ab_hooks->unlock(mutex) : pthread_mutex_unlock(mutex);
}

#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock ab_lock
#define pthread_mutex_unlock ab_unlock
#include "source_audio_buffers_fields.inc"
