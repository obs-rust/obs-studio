#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust signal_reconnect() (#6797), the "reconnect"
 * signal an output sends once its reconnect thread has started: the current
 * reconnect delay, and the signal itself, built on a fixed 128-byte calldata
 * with "timeout_sec" then "output" and sent on the output's own handler.
 * Rust turns the delay into whole seconds and decides what is sent. Hidden
 * in libobs: not EXPORT.
 *
 * signal_reconnect() is static in obs-output.c.h's unity group, where
 * output_reconnect() calls it: the inline forwarder below keeps that name,
 * on the hybrid's Rust body or the C reference's original
 * (libobs.ported-output-signal-reconnect). */

void obs_output_signal_reconnect(struct obs_output *output);

static inline void signal_reconnect(struct obs_output *output)
{
	obs_output_signal_reconnect(output);
}

uint32_t obs_output_signal_reconnect_retry_cur_msec(const struct obs_output *output);
uint32_t obs_output_signal_reconnect_retry_cur_msec(const struct obs_output *output)
{
	return output->reconnect_retry_cur_msec;
}

void obs_output_signal_reconnect_send(struct obs_output *output, long long timeout_sec);
void obs_output_signal_reconnect_send(struct obs_output *output, long long timeout_sec)
{
	struct calldata params;
	uint8_t stack[128];

	calldata_init_fixed(&params, stack, sizeof(stack));
	calldata_set_int(&params, "timeout_sec", timeout_sec);
	calldata_set_ptr(&params, "output", output);
	signal_handler_signal(output->context.signals, "reconnect", &params);
}
