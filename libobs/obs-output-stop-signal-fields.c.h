#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust stop_params_init(), signal_stop_params() and
 * signal_stop() (#6825), the "stop" signal an output sends when it stops or
 * its data capture ends: the copy of the last error (dup_last_error(), #2086)
 * and its free, the calldata's init, sets and free, the stop code, and the
 * signal on the output's own handler. Rust decides the order. Hidden in
 * libobs: not EXPORT.
 *
 * The three are static in obs-output.c.h's unity group, where
 * obs_output_actual_stop(), obs_output_end_data_capture_internal() and
 * end_data_capture_thread() call them: the inline forwarders below keep those
 * names, on the hybrid's Rust bodies or the C reference's originals
 * (libobs.ported-output-stop-signal). */

void obs_output_stop_params_init(struct obs_output *output, struct calldata *params);
void obs_output_signal_stop_params(struct obs_output *output, struct calldata *params);
void obs_output_stop_signal(struct obs_output *output);

static inline void stop_params_init(struct obs_output *output, struct calldata *params)
{
	obs_output_stop_params_init(output, params);
}

static inline void signal_stop_params(struct obs_output *output, struct calldata *params)
{
	obs_output_signal_stop_params(output, params);
}

static inline void signal_stop(struct obs_output *output)
{
	obs_output_stop_signal(output);
}

char *obs_output_stop_signal_dup_last_error(struct obs_output *output);
char *obs_output_stop_signal_dup_last_error(struct obs_output *output)
{
	return dup_last_error(output);
}

void obs_output_stop_signal_init(struct calldata *params);
void obs_output_stop_signal_init(struct calldata *params)
{
	calldata_init(params);
}

void obs_output_stop_signal_set_last_error(struct calldata *params, const char *last_error);
void obs_output_stop_signal_set_last_error(struct calldata *params, const char *last_error)
{
	calldata_set_string(params, "last_error", last_error);
}

void obs_output_stop_signal_free_last_error(char *last_error);
void obs_output_stop_signal_free_last_error(char *last_error)
{
	bfree(last_error);
}

int obs_output_stop_signal_stop_code(const struct obs_output *output);
int obs_output_stop_signal_stop_code(const struct obs_output *output)
{
	return output->stop_code;
}

void obs_output_stop_signal_set_code(struct calldata *params, long long code);
void obs_output_stop_signal_set_code(struct calldata *params, long long code)
{
	calldata_set_int(params, "code", code);
}

void obs_output_stop_signal_set_output(struct obs_output *output, struct calldata *params);
void obs_output_stop_signal_set_output(struct obs_output *output, struct calldata *params)
{
	calldata_set_ptr(params, "output", output);
}

void obs_output_stop_signal_send(struct obs_output *output, struct calldata *params);
void obs_output_stop_signal_send(struct obs_output *output, struct calldata *params)
{
	signal_handler_signal(output->context.signals, "stop", params);
}

void obs_output_stop_signal_free(struct calldata *params);
void obs_output_stop_signal_free(struct calldata *params)
{
	calldata_free(params);
}
