#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h that the original
 * obs_output_initialize_encoders() calls, for the C reference's isolated
 * group libobs.ported-output-initialize-encoders (#6212). Each forwards to
 * the live adapter obs-output-initialize-encoders-fields.c.h in
 * libobs.core-output, which calls the helper itself, so the original runs
 * the same code as before. */
bool obs_output_initialize_encoders_flag(const obs_output_t *output, const char *func, bool inverse_log);
bool obs_output_initialize_encoders_active(const obs_output_t *output);
bool obs_output_initialize_encoders_delay_active(const obs_output_t *output);

static inline bool active(const struct obs_output *output)
{
	return obs_output_initialize_encoders_active(output);
}

static inline bool delay_active(const struct obs_output *output)
{
	return obs_output_initialize_encoders_delay_active(output);
}

static inline bool log_flag_encoded(const struct obs_output *output, const char *func_name, bool inverse_log)
{
	return obs_output_initialize_encoders_flag(output, func_name, inverse_log);
}
