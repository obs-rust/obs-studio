#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_reconnect_attempt(), which
 * obs_output_signal_stop() reaches through the forwarder of
 * obs-output-reconnect-attempt-fields.c.h: the original static
 * output_reconnect() of obs-output-reconnect-attempt.c.h, later in the same
 * group (#6928). The hybrid's is the Rust one. */
static void output_reconnect(struct obs_output *output, bool was_reconnecting);
void obs_output_reconnect_attempt(struct obs_output *output, bool was_reconnecting);

void obs_output_reconnect_attempt(struct obs_output *output, bool was_reconnecting)
{
	output_reconnect(output, was_reconnecting);
}
