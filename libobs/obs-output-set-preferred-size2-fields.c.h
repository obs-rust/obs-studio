#include "libobs/build/libobs.pch.h"

/* The output and encoder steps of obs_output_set_preferred_size2() (#6218).
 * The Rust core runs them in the original's order; C keeps the NULL check
 * and its diagnostic, the flag checks, the active warning, every field and
 * the encoder call, so no layout is mirrored. The C reference's original
 * (libobs.ported-output-set-preferred-size2) reaches the unity-local helpers
 * of obs-output.c.h through the flag and active entries. */

/* Unity-local helpers remain in obs-output.c.h, later in this group. */
static inline bool active(const struct obs_output *output);
static inline bool flag_encoded(const struct obs_output *output);
static inline bool log_flag_video(const struct obs_output *output, const char *func_name);

bool obs_output_set_preferred_size2_valid(const obs_output_t *output, const char *func);
bool obs_output_set_preferred_size2_flag_video(const obs_output_t *output, const char *func);
bool obs_output_set_preferred_size2_active(const obs_output_t *output);
void obs_output_set_preferred_size2_warn_active(const obs_output_t *output);
void obs_output_set_preferred_size2_store(obs_output_t *output, uint32_t width, uint32_t height);
bool obs_output_set_preferred_size2_flag_encoded(const obs_output_t *output);
obs_encoder_t *obs_output_set_preferred_size2_slot(const obs_output_t *output, size_t idx);
void obs_output_set_preferred_size2_scale(obs_encoder_t *encoder, uint32_t width, uint32_t height);

/* obs_output_valid() names its argument: the parameter stays `output`. */
bool obs_output_set_preferred_size2_valid(const obs_output_t *output, const char *func)
{
	return obs_output_valid(output, func);
}

bool obs_output_set_preferred_size2_flag_video(const obs_output_t *output, const char *func)
{
	return log_flag_video(output, func);
}

bool obs_output_set_preferred_size2_active(const obs_output_t *output)
{
	return active(output);
}

void obs_output_set_preferred_size2_warn_active(const obs_output_t *output)
{
	blog(LOG_WARNING,
	     "output '%s': Cannot set the preferred "
	     "resolution while the output is active",
	     obs_output_get_name(output));
}

void obs_output_set_preferred_size2_store(obs_output_t *output, uint32_t width, uint32_t height)
{
	output->scaled_width = width;
	output->scaled_height = height;
}

bool obs_output_set_preferred_size2_flag_encoded(const obs_output_t *output)
{
	return flag_encoded(output);
}

obs_encoder_t *obs_output_set_preferred_size2_slot(const obs_output_t *output, size_t idx)
{
	return output->video_encoders[idx];
}

void obs_output_set_preferred_size2_scale(obs_encoder_t *encoder, uint32_t width, uint32_t height)
{
	obs_encoder_set_scaled_size(encoder, width, height);
}
