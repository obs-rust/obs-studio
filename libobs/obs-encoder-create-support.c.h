#include "libobs/build/libobs.pch.h"

/* The unity-local helper of obs-encoder-init-fields.c.h that the original
 * create_encoder() calls, for the C reference's isolated group
 * libobs.ported-encoder-create (#6612). It forwards to the live adapter
 * obs-encoder-create-fields.c.h in libobs.core-output, which calls the helper
 * itself, so the original runs the same code as before. */
bool obs_encoder_create_entry_init(obs_encoder_t *encoder, const char *name, obs_data_t *settings,
				   obs_data_t *hotkey_data);

static bool init_encoder(struct obs_encoder *encoder, const char *name, obs_data_t *settings, obs_data_t *hotkey_data)
{
	return obs_encoder_create_entry_init(encoder, name, settings, hotkey_data);
}
