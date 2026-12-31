#include "libobs/build/libobs.pch.h"

/* What the Rust owner of an encoder's callback list (obs-core,
 * ffi/encoder_callbacks.rs, #7706) needs from C: where the list is, and
 * callbacks_mutex. The list stays in struct obs_encoder, because the unchanged
 * C tests read and write it there; ci/test_encoder_callbacks_field_access.py
 * lists who else may.
 *
 * The mutex is locked here, not from Rust: on Windows, C and Rust can link
 * two pthread libraries with different mutex types. */

/* The owner mirrors struct encoder_callback. */
_Static_assert(sizeof(struct encoder_callback) == 3 * sizeof(void *), "struct encoder_callback");
_Static_assert(offsetof(struct encoder_callback, sent_first_packet) == 0, "encoder_callback.sent_first_packet");
_Static_assert(offsetof(struct encoder_callback, new_packet) == sizeof(void *), "encoder_callback.new_packet");
_Static_assert(offsetof(struct encoder_callback, param) == 2 * sizeof(void *), "encoder_callback.param");

struct darray *obs_encoder_callbacks_list(obs_encoder_t *encoder)
{
	return &encoder->callbacks.da;
}

void obs_encoder_callbacks_lock(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->callbacks_mutex);
}

void obs_encoder_callbacks_unlock(obs_encoder_t *encoder)
{
	pthread_mutex_unlock(&encoder->callbacks_mutex);
}
