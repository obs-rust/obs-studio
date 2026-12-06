#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h that the original
 * obs_output_set_service() calls, for the C reference's isolated group
 * libobs.ported-output-set-service (#6210). Each forwards to the live
 * adapter obs-output-set-service-fields.c.h in libobs.core-output, which
 * calls the helper itself, so the original runs the same code as before. */
bool obs_output_set_service_flag(const obs_output_t *output, const char *func);
bool obs_output_set_service_active(const obs_output_t *output);

static inline bool active(const struct obs_output *output)
{
	return obs_output_set_service_active(output);
}

static inline bool log_flag_service(const struct obs_output *output, const char *func_name)
{
	return obs_output_set_service_flag(output, func_name);
}
