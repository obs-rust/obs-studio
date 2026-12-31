/* The production adapters of the Rust owner of an encoder's callback list
 * (libobs/obs-encoder-callbacks-fields.c.h, #7706), compiled here once for
 * every test binary, and a test encoder whose list C fills and reads. */
#include "encoder_callbacks.h"
#include <stdlib.h>

static THREAD_LOCAL const struct oracle_encoder_callbacks_hooks *ec_hooks;

void oracle_encoder_callbacks_set(const struct oracle_encoder_callbacks_hooks *hooks)
{
	ec_hooks = hooks;
}

/* How often this thread holds the test encoder's mutex, and how often it has
 * locked it. */
static THREAD_LOCAL int ec_held;
static THREAD_LOCAL int ec_locks;

static int ec_lock(pthread_mutex_t *mutex)
{
	if (ec_hooks)
		return ec_hooks->lock(mutex);
	int ret = pthread_mutex_lock(mutex);
	ec_held++;
	ec_locks++;
	return ret;
}

static int ec_unlock(pthread_mutex_t *mutex)
{
	if (ec_hooks)
		return ec_hooks->unlock(mutex);
	ec_held--;
	return pthread_mutex_unlock(mutex);
}

struct obs_encoder *oracle_encoder_callbacks_new(void);
void oracle_encoder_callbacks_free(struct obs_encoder *encoder);
void oracle_encoder_callbacks_push(struct obs_encoder *encoder, encoded_callback_t new_packet, void *param, bool sent);
size_t oracle_encoder_callbacks_num(const struct obs_encoder *encoder);
bool oracle_encoder_callbacks_has_array(const struct obs_encoder *encoder);
const struct encoder_callback *oracle_encoder_callbacks_at(const struct obs_encoder *encoder, size_t idx);
void oracle_encoder_callbacks_held(int *held, int *locks);

struct obs_encoder *oracle_encoder_callbacks_new(void)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	if (!encoder || pthread_mutex_init_recursive(&encoder->callbacks_mutex) != 0)
		abort();
	ec_held = 0;
	ec_locks = 0;
	return encoder;
}

void oracle_encoder_callbacks_free(struct obs_encoder *encoder)
{
	da_free(encoder->callbacks);
	pthread_mutex_destroy(&encoder->callbacks_mutex);
	free(encoder);
}

void oracle_encoder_callbacks_push(struct obs_encoder *encoder, encoded_callback_t new_packet, void *param, bool sent)
{
	struct encoder_callback cb = {sent, new_packet, param};
	da_push_back(encoder->callbacks, &cb);
}

size_t oracle_encoder_callbacks_num(const struct obs_encoder *encoder)
{
	return encoder->callbacks.num;
}

bool oracle_encoder_callbacks_has_array(const struct obs_encoder *encoder)
{
	return encoder->callbacks.array != NULL;
}

const struct encoder_callback *oracle_encoder_callbacks_at(const struct obs_encoder *encoder, size_t idx)
{
	return encoder->callbacks.array + idx;
}

void oracle_encoder_callbacks_held(int *held, int *locks)
{
	*held = ec_held;
	*locks = ec_locks;
}

#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock ec_lock
#define pthread_mutex_unlock ec_unlock
#include "encoder_callbacks_fields.inc"
