#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h that the original
 * obs_output_set_preferred_size2() calls, for the C reference's isolated
 * group libobs.ported-output-set-preferred-size2 (#6218). Each forwards to
 * the live adapter obs-output-set-preferred-size2-fields.c.h in
 * libobs.core-output, which calls the helper itself, so the original runs
 * the same code as before. */
bool obs_output_set_preferred_size2_flag_video(const obs_output_t *output, const char *func);
bool obs_output_set_preferred_size2_active(const obs_output_t *output);
bool obs_output_set_preferred_size2_flag_encoded(const obs_output_t *output);

static inline bool active(const struct obs_output *output)
{
	return obs_output_set_preferred_size2_active(output);
}

static inline bool flag_encoded(const struct obs_output *output)
{
	return obs_output_set_preferred_size2_flag_encoded(output);
}

static inline bool log_flag_video(const struct obs_output *output, const char *func_name)
{
	return obs_output_set_preferred_size2_flag_video(output, func_name);
}
