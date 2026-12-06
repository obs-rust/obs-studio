#include "libobs/build/libobs.pch.h"

/* The output and encoder steps of obs_output_initialize_encoders() (#6212).
 * The Rust core runs them in the original's order; C keeps the NULL check
 * and its diagnostic, the flag check and its warning, the active and delay
 * loads, every field, the encoder initialization and the last-error copy,
 * so no layout is mirrored. The C reference's original
 * (libobs.ported-output-initialize-encoders) reaches the unity-local
 * helpers of obs-output.c.h through the flag, active and delay entries. */

/* Unity-local helpers remain in obs-output.c.h, later in this group. */
static inline bool active(const struct obs_output *output);
static inline bool delay_active(const struct obs_output *output);
static inline bool log_flag_encoded(const struct obs_output *output, const char *func_name, bool inverse_log);

bool obs_output_initialize_encoders_valid(const obs_output_t *output, const char *func);
bool obs_output_initialize_encoders_flag(const obs_output_t *output, const char *func, bool inverse_log);
bool obs_output_initialize_encoders_active(const obs_output_t *output);
bool obs_output_initialize_encoders_delay_active(const obs_output_t *output);
uint32_t obs_output_initialize_encoders_flags(const obs_output_t *output);
size_t obs_output_initialize_encoders_video_slots(void);
size_t obs_output_initialize_encoders_audio_slots(void);
obs_encoder_t *obs_output_initialize_encoders_video(const obs_output_t *output, size_t idx);
obs_encoder_t *obs_output_initialize_encoders_audio(const obs_output_t *output, size_t idx);
bool obs_output_initialize_encoders_init(obs_encoder_t *encoder);
void obs_output_initialize_encoders_take_error(obs_output_t *output, obs_encoder_t *encoder);

/* obs_output_valid() names its argument: the parameter stays `output`. */
bool obs_output_initialize_encoders_valid(const obs_output_t *output, const char *func)
{
	return obs_output_valid(output, func);
}

bool obs_output_initialize_encoders_flag(const obs_output_t *output, const char *func, bool inverse_log)
{
	return log_flag_encoded(output, func, inverse_log);
}

bool obs_output_initialize_encoders_active(const obs_output_t *output)
{
	return active(output);
}

bool obs_output_initialize_encoders_delay_active(const obs_output_t *output)
{
	return delay_active(output);
}

uint32_t obs_output_initialize_encoders_flags(const obs_output_t *output)
{
	return output->info.flags;
}

size_t obs_output_initialize_encoders_video_slots(void)
{
	return MAX_OUTPUT_VIDEO_ENCODERS;
}

size_t obs_output_initialize_encoders_audio_slots(void)
{
	return MAX_OUTPUT_AUDIO_ENCODERS;
}

obs_encoder_t *obs_output_initialize_encoders_video(const obs_output_t *output, size_t idx)
{
	return output->video_encoders[idx];
}

obs_encoder_t *obs_output_initialize_encoders_audio(const obs_output_t *output, size_t idx)
{
	return output->audio_encoders[idx];
}

bool obs_output_initialize_encoders_init(obs_encoder_t *encoder)
{
	return obs_encoder_initialize(encoder);
}

void obs_output_initialize_encoders_take_error(obs_output_t *output, obs_encoder_t *encoder)
{
	obs_output_set_last_error(output, obs_encoder_get_last_error(encoder));
}
