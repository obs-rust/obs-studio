#include "libobs/build/libobs.pch.h"

/* The reconnect signal an output sends once its reconnect thread has
 * started (#6797). Moved verbatim out of obs-output.c.h. */

static inline void signal_reconnect(struct obs_output *output)
{
	struct calldata params;
	uint8_t stack[128];

	calldata_init_fixed(&params, stack, sizeof(stack));
	calldata_set_int(&params, "timeout_sec", output->reconnect_retry_cur_msec / 1000);
	calldata_set_ptr(&params, "output", output);
	signal_handler_signal(output->context.signals, "reconnect", &params);
}
