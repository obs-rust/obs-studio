#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_dup_last_error(), which stop_params_init()
 * reaches through the forwarder of obs-output-dup-last-error-fields.c.h:
 * the original static dup_last_error() of obs-output-dup-last-error.c.h,
 * later in the same group (#6725). The hybrid's is the Rust one. */
static char *dup_last_error(struct obs_output *output);
char *obs_output_dup_last_error(obs_output_t *output);

char *obs_output_dup_last_error(obs_output_t *output)
{
	return dup_last_error(output);
}
