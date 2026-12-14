#include "libobs/build/libobs.pch.h"

/* The stop signal an output sends when its data capture ends or it stops
 * (#6825). Moved verbatim out of obs-output.c.h. */

/* Copies the last error: the stop signal can be sent after a thread that
 * frees it has started (#2086). */
static inline void stop_params_init(struct obs_output *output, struct calldata *params)
{
	char *last_error = dup_last_error(output);
	calldata_init(params);
	calldata_set_string(params, "last_error", last_error);
	bfree(last_error);
	calldata_set_int(params, "code", output->stop_code);
	calldata_set_ptr(params, "output", output);
}

static inline void signal_stop_params(struct obs_output *output, struct calldata *params)
{
	signal_handler_signal(output->context.signals, "stop", params);
	calldata_free(params);
}

static inline void signal_stop(struct obs_output *output)
{
	struct calldata params;
	stop_params_init(output, &params);
	signal_stop_params(output, &params);
}
