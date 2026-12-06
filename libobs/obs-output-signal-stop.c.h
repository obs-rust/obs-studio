#include "libobs/build/libobs.pch.h"

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool reconnecting(const struct obs_output *output);
static inline bool delay_active(const struct obs_output *output);
static void obs_output_end_data_capture_internal(obs_output_t *output, bool signal);
static void output_reconnect(struct obs_output *output, bool was_reconnecting);

static inline bool check_reconnect_cb(obs_output_t *output, int code)
{
	if (!output->reconnect_callback.reconnect_cb)
		return true;

	return output->reconnect_callback.reconnect_cb(output->reconnect_callback.param, output, code);
}

static inline bool can_reconnect(obs_output_t *output, int code)
{
	bool reconnect_active = obs_output_reconnect_active(output->reconnect_retry_max);

	if (reconnect_active && !check_reconnect_cb(output, code))
		return false;

	return obs_output_reconnect_can(reconnecting(output), reconnect_active, code);
}

void obs_output_signal_stop(obs_output_t *output, int code)
{
	if (!obs_output_valid(output, "obs_output_signal_stop"))
		return;

	output->stop_code = code;

	if (can_reconnect(output, code)) {
		bool was_reconnecting = reconnecting(output);

		if (delay_active(output))
			os_atomic_inc_long(&output->delay_restart_refs);
		/* Intentional difference from upstream (#5722): mark the output
		 * reconnecting before the capture ends, or a delayed packet that
		 * comes due in between is released instead of held by
		 * OBS_OUTPUT_DELAY_PRESERVE. output_reconnect() still sees the
		 * state from before. */
		if (obs_output_reconnect_hold_first(delay_active(output)))
			os_atomic_set_bool(&output->reconnecting, true);
		obs_output_end_data_capture_internal(output, false);
		output_reconnect(output, was_reconnecting);
	} else {
		/* Ending the data capture below clears delay_capturing only
		 * while the delay is active, so clear both here, as a stop
		 * does: a set delay_capturing makes the next delayed start
		 * skip its "start" signal and pass its packets on early. */
		if (delay_active(output)) {
			os_atomic_set_bool(&output->delay_capturing, false);
			os_atomic_set_bool(&output->delay_active, false);
		}
		if (reconnecting(output))
			os_atomic_set_bool(&output->reconnecting, false);
		obs_output_end_data_capture(output);
	}
}
