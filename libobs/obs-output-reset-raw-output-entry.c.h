#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_reset_raw_output(), which a raw output's
 * first start reaches through the forwarder of
 * obs-output-reset-raw-output-fields.c.h: the original static
 * reset_raw_output() of obs-output-reset-raw-output.c.h, later in the same
 * group (#6774). The hybrid's is the Rust one. */
static void reset_raw_output(obs_output_t *output);
void obs_output_reset_raw_output(obs_output_t *output);

void obs_output_reset_raw_output(obs_output_t *output)
{
	reset_raw_output(output);
}
