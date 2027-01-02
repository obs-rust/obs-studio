/* The production adapters of the Rust guard of an encoder's init_mutex
 * (libobs/obs-encoder-init-lock-fields.c.h, #7706), compiled here once for every
 * test binary, and a test encoder with a real mutex. */
#include "encoder_init_lock.h"
#include <stdlib.h>

static THREAD_LOCAL const struct oracle_encoder_init_lock_hooks *eil_hooks;

void oracle_encoder_init_lock_set(const struct oracle_encoder_init_lock_hooks *hooks)
{
	eil_hooks = hooks;
}

static int eil_lock(pthread_mutex_t *mutex)
{
	return eil_hooks && eil_hooks->lock ? eil_hooks->lock(mutex) : pthread_mutex_lock(mutex);
}

static int eil_unlock(pthread_mutex_t *mutex)
{
	return eil_hooks && eil_hooks->unlock ? eil_hooks->unlock(mutex) : pthread_mutex_unlock(mutex);
}

static int eil_trylock(pthread_mutex_t *mutex)
{
	return eil_hooks && eil_hooks->trylock ? eil_hooks->trylock(mutex) : pthread_mutex_trylock(mutex);
}

struct obs_encoder *oracle_encoder_init_lock_new(void);
void oracle_encoder_init_lock_delete(struct obs_encoder *encoder);
bool oracle_encoder_init_lock_is_held(struct obs_encoder *encoder);

/* An encoder whose init_mutex is recursive, as obs_encoder_init() makes it. */
struct obs_encoder *oracle_encoder_init_lock_new(void)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	if (!encoder || pthread_mutex_init_recursive(&encoder->init_mutex) != 0)
		abort();
	return encoder;
}

void oracle_encoder_init_lock_delete(struct obs_encoder *encoder)
{
	pthread_mutex_destroy(&encoder->init_mutex);
	free(encoder);
}

/* Whether another thread holds the mutex. Call it from a thread that does not. */
bool oracle_encoder_init_lock_is_held(struct obs_encoder *encoder)
{
	if (pthread_mutex_trylock(&encoder->init_mutex) != 0)
		return true;
	pthread_mutex_unlock(&encoder->init_mutex);
	return false;
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#pragma push_macro("pthread_mutex_trylock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef pthread_mutex_trylock
#define pthread_mutex_lock eil_lock
#define pthread_mutex_unlock eil_unlock
#define pthread_mutex_trylock eil_trylock
#include "encoder_init_lock_fields.inc"
#undef pthread_mutex_trylock
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_trylock")
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
