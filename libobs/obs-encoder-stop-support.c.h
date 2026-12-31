#include "libobs/build/libobs.pch.h"

/* What the original obs_encoder_stop() calls in obs-encoder.c.h, for the C
 * reference's isolated group libobs.ported-encoder-stop. remove_connection()
 * forwards to the live adapter obs-encoder-stop-fields.c.h in
 * libobs.core-output, so the original runs the same code as before.
 * get_callback_idx() is the original, which only the reference uses (#7706). */
void obs_encoder_stop_entry_remove_connection(obs_encoder_t *encoder, bool shutdown);

static void remove_connection(struct obs_encoder *encoder, bool shutdown)
{
	obs_encoder_stop_entry_remove_connection(encoder, shutdown);
}

static inline size_t get_callback_idx(const struct obs_encoder *encoder, encoded_callback_t new_packet, void *param)
{
	for (size_t i = 0; i < encoder->callbacks.num; i++) {
		struct encoder_callback *cb = encoder->callbacks.array + i;

		if (cb->new_packet == new_packet && cb->param == param)
			return i;
	}

	return DARRAY_INVALID;
}
