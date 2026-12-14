#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_signal_reconnect(), which output_reconnect()
 * reaches through the forwarder of obs-output-signal-reconnect-fields.c.h:
 * the original static signal_reconnect() of obs-output-signal-reconnect.c.h,
 * later in the same group (#6797). The hybrid's is the Rust one. */
static inline void signal_reconnect(struct obs_output *output);
void obs_output_signal_reconnect(struct obs_output *output);

void obs_output_signal_reconnect(struct obs_output *output)
{
	signal_reconnect(output);
}
