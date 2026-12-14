#include "libobs/build/libobs.pch.h"

/* The unity-local helper of obs-output.c.h's group that the original
 * stop_params_init() calls, for the C reference's isolated group
 * libobs.ported-output-stop-signal (#6825): dup_last_error() forwards to
 * obs_output_dup_last_error(), as the core group's forwarder does
 * (obs-output-dup-last-error-fields.c.h). */
char *obs_output_dup_last_error(obs_output_t *output);

static inline char *dup_last_error(struct obs_output *output)
{
	return obs_output_dup_last_error(output);
}
