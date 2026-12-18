#include "libobs/build/libobs.pch.h"

/* The reconnect signal an output sends once its reconnect thread has
 * started (#6797). Moved verbatim out of obs-output.c.h. */

/* msec: the delay output_reconnect() read before it started the reconnect
 * thread. That thread's next attempt can grow
 * output->reconnect_retry_cur_msec at any time (#7014). */
static inline void signal_reconnect(struct obs_output *output, uint32_t msec)
{
	struct calldata params;
	uint8_t stack[128];

	calldata_init_fixed(&params, stack, sizeof(stack));
	calldata_set_int(&params, "timeout_sec", msec / 1000);
	calldata_set_ptr(&params, "output", output);
	signal_handler_signal(output->context.signals, "reconnect", &params);
}
