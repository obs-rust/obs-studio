#include "libobs/build/libobs.pch.h"

/* full_stop(), which an encode error runs: send_off_encoder_packet() when a
 * plugin's encode fails, and the GPU encode thread (obs-video.c.h) when a
 * texture encode fails (#6293). gpu_encode_available() (obs-encoder.c.h) and
 * remove_connection() (obs-encoder-remove-connection.c.h) come later in the
 * unit. */
static inline bool gpu_encode_available(const struct obs_encoder *encoder);
static void remove_connection(struct obs_encoder *encoder, bool shutdown);

void full_stop(struct obs_encoder *encoder);

void full_stop(struct obs_encoder *encoder)
{
	if (encoder) {
		/* stopping a texture encoder waits for the gpu encode thread,
		 * which is this thread, so let the outputs stop it when they
		 * end capture. Flag it before they can. */
		bool gpu_encode = gpu_encode_available(encoder);
		if (gpu_encode)
			os_atomic_set_bool(&encoder->gpu_encode_failed, true);

		/* Free the callbacks before any output stops (#6381): a forced
		 * stop of an output that never got a packet ends its capture
		 * on a thread (#3739), whose obs_encoder_stop() would otherwise
		 * shut the encoder down on the last callback while the
		 * remove_connection() below runs too. A texture encoder keeps
		 * them: its outputs stop it. */
		if (!gpu_encode) {
			pthread_mutex_lock(&encoder->callbacks_mutex);
			da_free(encoder->callbacks);
			pthread_mutex_unlock(&encoder->callbacks_mutex);
		}

		pthread_mutex_lock(&encoder->outputs_mutex);
		for (size_t i = 0; i < encoder->outputs.num; i++) {
			struct obs_output *output = encoder->outputs.array[i];

			/* force stopping an output that isn't running leaves
			 * its stopping event unsignalled, which blocks its
			 * next start */
			if (!obs_output_active(output))
				continue;

			obs_output_force_stop(output);

			pthread_mutex_lock(&output->interleaved_mutex);
			output->info.encoded_packet(output->context.data, NULL);
			pthread_mutex_unlock(&output->interleaved_mutex);
		}
		pthread_mutex_unlock(&encoder->outputs_mutex);

		if (gpu_encode)
			return;

		remove_connection(encoder, false);
	}
}
