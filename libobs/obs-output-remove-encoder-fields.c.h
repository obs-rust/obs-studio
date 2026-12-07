#include "libobs/build/libobs.pch.h"

/* The output and encoder steps of obs_output_remove_encoder() and
 * obs_output_remove_encoder_internal() (#6259). The Rust core runs them in
 * the original's order and decides which slots to look in; C keeps the NULL
 * check and its diagnostic, the active load, the encoder's type, every slot
 * read and clear, and obs_encoder_release(), so no layout is mirrored. The
 * C reference's original (libobs.ported-output-remove-encoder) reaches the
 * unity-local active() of obs-output.c.h through these entries. Hidden in
 * libobs: not EXPORT. */

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool active(const struct obs_output *output);

bool obs_output_remove_encoder_entry_valid(const obs_output_t *output, const char *func);
bool obs_output_remove_encoder_entry_active(const obs_output_t *output);
int obs_output_remove_encoder_entry_encoder_type(const obs_encoder_t *encoder);
obs_encoder_t *obs_output_remove_encoder_entry_slot(const obs_output_t *output, bool audio, size_t idx);
void obs_output_remove_encoder_entry_clear_slot(obs_output_t *output, bool audio, size_t idx);
void obs_output_remove_encoder_entry_release(obs_encoder_t *encoder);

/* obs_output_valid() names its argument: the parameter stays `output`. */
bool obs_output_remove_encoder_entry_valid(const obs_output_t *output, const char *func)
{
	return obs_output_valid(output, func);
}

bool obs_output_remove_encoder_entry_active(const obs_output_t *output)
{
	return active(output);
}

int obs_output_remove_encoder_entry_encoder_type(const obs_encoder_t *encoder)
{
	return (int)encoder->info.type;
}

obs_encoder_t *obs_output_remove_encoder_entry_slot(const obs_output_t *output, bool audio, size_t idx)
{
	return audio ? output->audio_encoders[idx] : output->video_encoders[idx];
}

void obs_output_remove_encoder_entry_clear_slot(obs_output_t *output, bool audio, size_t idx)
{
	if (audio)
		output->audio_encoders[idx] = NULL;
	else
		output->video_encoders[idx] = NULL;
}

void obs_output_remove_encoder_entry_release(obs_encoder_t *encoder)
{
	obs_encoder_release(encoder);
}
