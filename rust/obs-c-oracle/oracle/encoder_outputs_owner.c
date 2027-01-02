/* The production adapters of the Rust owner of an encoder's output list
 * (libobs/obs-encoder-outputs-fields.c.h, #7706), compiled here once for every
 * test binary, and a test encoder that C fills and reads. */
#include "encoder_outputs_owner.h"
#include <stdlib.h>

static THREAD_LOCAL const struct oracle_encoder_outputs_hooks *eoo_hooks;

void oracle_encoder_outputs_set(const struct oracle_encoder_outputs_hooks *hooks)
{
	eoo_hooks = hooks;
}

static int eoo_lock(pthread_mutex_t *mutex)
{
	return eoo_hooks && eoo_hooks->lock ? eoo_hooks->lock(mutex) : pthread_mutex_lock(mutex);
}

static int eoo_unlock(pthread_mutex_t *mutex)
{
	return eoo_hooks && eoo_hooks->unlock ? eoo_hooks->unlock(mutex) : pthread_mutex_unlock(mutex);
}

static int eoo_trylock(pthread_mutex_t *mutex)
{
	return eoo_hooks && eoo_hooks->trylock ? eoo_hooks->trylock(mutex) : pthread_mutex_trylock(mutex);
}

struct obs_encoder *oracle_encoder_outputs_new(void);
void oracle_encoder_outputs_delete(struct obs_encoder *encoder);
void oracle_encoder_outputs_push(struct obs_encoder *encoder, struct obs_output *output);
size_t oracle_encoder_outputs_get(struct obs_encoder *encoder, struct obs_output **outputs, size_t max);
size_t oracle_encoder_outputs_count(const struct obs_encoder *encoder);
struct obs_output *oracle_encoder_outputs_at(const struct obs_encoder *encoder, size_t index);
void oracle_encoder_outputs_erase(struct obs_encoder *encoder, size_t index);
bool oracle_encoder_outputs_is_locked(struct obs_encoder *encoder);

/* An encoder with an initialized outputs mutex and no outputs. */
struct obs_encoder *oracle_encoder_outputs_new(void)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	if (!encoder || pthread_mutex_init(&encoder->outputs_mutex, NULL) != 0)
		abort();
	return encoder;
}

void oracle_encoder_outputs_delete(struct obs_encoder *encoder)
{
	da_free(encoder->outputs);
	pthread_mutex_destroy(&encoder->outputs_mutex);
	free(encoder);
}

void oracle_encoder_outputs_push(struct obs_encoder *encoder, struct obs_output *output)
{
	da_push_back(encoder->outputs, &output);
}

/* Copies the first `max` outputs; returns how many there are. */
size_t oracle_encoder_outputs_get(struct obs_encoder *encoder, struct obs_output **outputs, size_t max)
{
	for (size_t i = 0; i < encoder->outputs.num && i < max; i++)
		outputs[i] = encoder->outputs.array[i];
	return encoder->outputs.num;
}

/* Single steps, for the mutants of encoder_outputs.c. */
size_t oracle_encoder_outputs_count(const struct obs_encoder *encoder)
{
	return encoder->outputs.num;
}

struct obs_output *oracle_encoder_outputs_at(const struct obs_encoder *encoder, size_t index)
{
	return encoder->outputs.array[index];
}

void oracle_encoder_outputs_erase(struct obs_encoder *encoder, size_t index)
{
	da_erase(encoder->outputs, index);
}

/* Whether a thread holds the mutex. Call it from a thread that does not. */
bool oracle_encoder_outputs_is_locked(struct obs_encoder *encoder)
{
	if (pthread_mutex_trylock(&encoder->outputs_mutex) != 0)
		return true;
	pthread_mutex_unlock(&encoder->outputs_mutex);
	return false;
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#pragma push_macro("pthread_mutex_trylock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef pthread_mutex_trylock
#define pthread_mutex_lock eoo_lock
#define pthread_mutex_unlock eoo_unlock
#define pthread_mutex_trylock eoo_trylock
#include "encoder_outputs_fields.inc"
#undef pthread_mutex_trylock
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_trylock")
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
