#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h that the original
 * obs_output_signal_stop() calls, for the C reference's isolated group
 * libobs.ported-output-signal-stop (#6244). Each forwards to the live
 * adapter obs-output-signal-stop-fields.c.h in libobs.core-output, which
 * calls the helper itself, so the original runs the same code as before. */
bool obs_output_signal_stop_entry_reconnecting(const obs_output_t *output);
bool obs_output_signal_stop_entry_delay_active(const obs_output_t *output);
void obs_output_signal_stop_entry_end_for_reconnect(obs_output_t *output);
void obs_output_signal_stop_entry_reconnect(obs_output_t *output, bool was_reconnecting);

static inline bool reconnecting(const struct obs_output *output)
{
	return obs_output_signal_stop_entry_reconnecting(output);
}

static inline bool delay_active(const struct obs_output *output)
{
	return obs_output_signal_stop_entry_delay_active(output);
}

static void obs_output_end_data_capture_internal(obs_output_t *output, bool signal)
{
	/* The original only ends a capture for a reconnect here. */
	(void)signal;
	obs_output_signal_stop_entry_end_for_reconnect(output);
}

static void output_reconnect(struct obs_output *output, bool was_reconnecting)
{
	obs_output_signal_stop_entry_reconnect(output, was_reconnecting);
}
