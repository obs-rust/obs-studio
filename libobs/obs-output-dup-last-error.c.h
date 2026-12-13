#include "libobs/build/libobs.pch.h"

/* The last error an output's stop signal carries (#6725). Moved verbatim
 * out of obs-output.c.h. */

/* obs_output_get_last_error, copied under each encoder's lock: an
 * end-capture thread can be shutting the encoders down (#2110). */
static char *dup_last_error(struct obs_output *output)
{
	if (output->last_error_message)
		return bstrdup(output->last_error_message);

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		obs_encoder_t *vencoder = output->video_encoders[i];
		char *message = vencoder ? obs_encoder_dup_last_error(vencoder) : NULL;
		if (message)
			return message;
	}

	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		obs_encoder_t *aencoder = output->audio_encoders[i];
		char *message = aencoder ? obs_encoder_dup_last_error(aencoder) : NULL;
		if (message)
			return message;
	}

	return NULL;
}
