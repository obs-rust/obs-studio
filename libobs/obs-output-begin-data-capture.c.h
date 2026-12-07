#include "libobs/build/libobs.pch.h"

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool active(const struct obs_output *output);
static inline bool reconnecting(const struct obs_output *output);
static inline bool delay_active(const struct obs_output *output);
static bool begin_delayed_capture(obs_output_t *output);
static void reset_raw_output(obs_output_t *output);
static bool can_begin_data_capture(const struct obs_output *output);
static inline void pair_encoders(obs_output_t *output);
static void hook_data_capture(struct obs_output *output);
static void calculate_batch_size(struct obs_output *output);
static inline void signal_start(struct obs_output *output);
static inline void signal_reconnect_success(struct obs_output *output);

static bool obs_output_begin_data_capture_internal(obs_output_t *output)
{
	if (delay_active(output))
		return begin_delayed_capture(output);
	if (active(output))
		return false;

	os_atomic_set_long(&output->total_frames, 0);
	os_atomic_set_bool(&output->delivered_packet, false);

	if (obs_output_start_reset_raw(output->info.flags))
		reset_raw_output(output);

	if (!can_begin_data_capture(output))
		return false;

	if (obs_output_start_pair(output->info.flags))
		pair_encoders(output);

	os_atomic_set_bool(&output->data_active, true);
	hook_data_capture(output);

	calculate_batch_size(output);

	if (obs_output_start_service(output->info.flags))
		obs_service_activate(output->service);

	do_output_signal(output, "activate");
	os_atomic_set_bool(&output->active, true);

	if (reconnecting(output)) {
		signal_reconnect_success(output);
		os_atomic_set_bool(&output->reconnecting, false);

	} else if (delay_active(output)) {
		do_output_signal(output, "starting");

	} else {
		signal_start(output);
	}

	return true;
}

bool obs_output_begin_data_capture(obs_output_t *output, uint32_t flags)
{
	UNUSED_PARAMETER(flags);

	if (!obs_output_valid(output, "obs_output_begin_data_capture"))
		return false;

	bool success = obs_output_begin_data_capture_internal(output);

	/* Cleared only after active is set, so that another output always
	 * sees this one as starting or active while it needs its encoders.
	 * Also cleared on failure, so that the flag cannot stay set. */
	os_atomic_set_bool(&output->starting, false);
	return success;
}
