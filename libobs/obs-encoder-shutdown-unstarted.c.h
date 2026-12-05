#include "libobs/build/libobs.pch.h"

/* obs_encoder_shutdown_unstarted(), which an output's end-capture thread
 * calls for every encoder of an output that stopped before its data capture
 * began (#6193). */
#define encoder_active(encoder) os_atomic_load_bool(&encoder->active)

/* Shuts down an encoder that was initialized for an output that stopped
 * without starting it, for example a stream that failed to connect. The
 * encoder is left alone while it is running, or while an output that uses it
 * is starting, running, reconnecting or delaying (another output, or the same
 * one started again), since that output still needs it.
 *
 * Called from the output's end-capture thread. Lock order is outputs_mutex,
 * then init_mutex, as in full_stop(). Both are only tried: full_stop() holds
 * outputs_mutex while it force-stops outputs, and a forced stop can join this
 * thread. If either is busy the encoder stays initialized, as it did before
 * this function existed, until the next normal stop. */
void obs_encoder_shutdown_unstarted(obs_encoder_t *encoder)
{
	if (!obs_encoder_bind_locked(pthread_mutex_trylock(&encoder->outputs_mutex)))
		return;
	if (!obs_encoder_bind_locked(pthread_mutex_trylock(&encoder->init_mutex))) {
		pthread_mutex_unlock(&encoder->outputs_mutex);
		return;
	}

	bool needed = encoder_active(encoder);
	for (size_t i = 0; !needed && i < encoder->outputs.num; i++) {
		const struct obs_output *output = encoder->outputs.array[i];
		needed = obs_output_needs_encoders(output);
	}

	if (obs_encoder_bind_shutdown_unstarted(encoder->initialized, needed)) {
		obs_encoder_shutdown(encoder);
		encoder->initialized = false;
	}

	pthread_mutex_unlock(&encoder->init_mutex);
	pthread_mutex_unlock(&encoder->outputs_mutex);
}

#undef encoder_active
