/* The production adapters of the Rust owner of an encoder's regions of interest
 * (libobs/obs-encoder-regions-fields.c.h, #7706), compiled here once for every
 * test binary, and a test encoder that C fills and reads. */
#include "encoder_regions.h"
#include <stdlib.h>

static THREAD_LOCAL const struct oracle_encoder_regions_hooks *er_hooks;

void oracle_encoder_regions_set(const struct oracle_encoder_regions_hooks *hooks)
{
	er_hooks = hooks;
}

static int er_lock(pthread_mutex_t *mutex)
{
	return er_hooks ? er_hooks->lock(mutex) : pthread_mutex_lock(mutex);
}

static int er_unlock(pthread_mutex_t *mutex)
{
	return er_hooks ? er_hooks->unlock(mutex) : pthread_mutex_unlock(mutex);
}

struct obs_encoder *oracle_encoder_regions_new(void);
void oracle_encoder_regions_delete(struct obs_encoder *encoder);
void oracle_encoder_regions_push(struct obs_encoder *encoder, const struct obs_encoder_roi *region);
size_t oracle_encoder_regions_get(struct obs_encoder *encoder, struct obs_encoder_roi *regions, size_t max);
uint32_t oracle_encoder_regions_changes(struct obs_encoder *encoder);
void oracle_encoder_regions_set_changes(struct obs_encoder *encoder, uint32_t changes);
bool oracle_encoder_regions_is_locked(struct obs_encoder *encoder);

/* An encoder with an initialized region mutex and no regions. */
struct obs_encoder *oracle_encoder_regions_new(void)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	if (!encoder || pthread_mutex_init(&encoder->roi_mutex, NULL) != 0)
		abort();
	return encoder;
}

void oracle_encoder_regions_delete(struct obs_encoder *encoder)
{
	da_free(encoder->roi);
	pthread_mutex_destroy(&encoder->roi_mutex);
	free(encoder);
}

void oracle_encoder_regions_push(struct obs_encoder *encoder, const struct obs_encoder_roi *region)
{
	da_push_back(encoder->roi, region);
}

/* Copies the first `max` regions; returns how many there are. */
size_t oracle_encoder_regions_get(struct obs_encoder *encoder, struct obs_encoder_roi *regions, size_t max)
{
	for (size_t i = 0; i < encoder->roi.num && i < max; i++)
		regions[i] = encoder->roi.array[i];
	return encoder->roi.num;
}

uint32_t oracle_encoder_regions_changes(struct obs_encoder *encoder)
{
	return encoder->roi_increment;
}

void oracle_encoder_regions_set_changes(struct obs_encoder *encoder, uint32_t changes)
{
	encoder->roi_increment = changes;
}

/* Whether a thread holds the mutex. Call it from a thread that does not. */
bool oracle_encoder_regions_is_locked(struct obs_encoder *encoder)
{
	if (pthread_mutex_trylock(&encoder->roi_mutex) != 0)
		return true;
	pthread_mutex_unlock(&encoder->roi_mutex);
	return false;
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock er_lock
#define pthread_mutex_unlock er_unlock
#include "encoder_regions_fields.inc"
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
