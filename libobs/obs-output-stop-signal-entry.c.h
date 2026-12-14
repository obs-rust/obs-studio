#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_stop_params_init(),
 * obs_output_signal_stop_params() and obs_output_stop_signal(), which
 * obs_output_actual_stop(), obs_output_end_data_capture_internal() and
 * end_data_capture_thread() reach through the forwarders of
 * obs-output-stop-signal-fields.c.h: the original static bodies of
 * obs-output-stop-signal.c.h, later in the same group (#6825). The hybrid's
 * are the Rust ones. */
static inline void stop_params_init(struct obs_output *output, struct calldata *params);
static inline void signal_stop_params(struct obs_output *output, struct calldata *params);
static inline void signal_stop(struct obs_output *output);
void obs_output_stop_params_init(struct obs_output *output, struct calldata *params);
void obs_output_signal_stop_params(struct obs_output *output, struct calldata *params);
void obs_output_stop_signal(struct obs_output *output);

void obs_output_stop_params_init(struct obs_output *output, struct calldata *params)
{
	stop_params_init(output, params);
}

void obs_output_signal_stop_params(struct obs_output *output, struct calldata *params)
{
	signal_stop_params(output, params);
}

void obs_output_stop_signal(struct obs_output *output)
{
	signal_stop(output);
}
