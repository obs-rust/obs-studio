#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h that the original
 * obs_output_actual_stop() calls, for the C reference's isolated group
 * libobs.ported-output-actual-stop (#6256). Each forwards to the live
 * adapter obs-output-actual-stop-fields.c.h in libobs.core-output, which
 * calls the helper itself, so the original runs the same code as before. */
bool obs_output_actual_stop_entry_active(const obs_output_t *output);
bool obs_output_actual_stop_entry_reconnecting(const obs_output_t *output);
bool obs_output_actual_stop_entry_stopping(const obs_output_t *output);
bool obs_output_actual_stop_entry_delay_active(const obs_output_t *output);
bool obs_output_actual_stop_entry_delay_capturing(const obs_output_t *output);
bool obs_output_actual_stop_entry_data_active(obs_output_t *output);
void obs_output_actual_stop_entry_signal_stop(obs_output_t *output);
void obs_output_actual_stop_entry_join_end_data_capture(obs_output_t *output);

static inline bool active(const struct obs_output *output)
{
	return obs_output_actual_stop_entry_active(output);
}

static inline bool reconnecting(const struct obs_output *output)
{
	return obs_output_actual_stop_entry_reconnecting(output);
}

static inline bool stopping(const struct obs_output *output)
{
	return obs_output_actual_stop_entry_stopping(output);
}

static inline bool delay_active(const struct obs_output *output)
{
	return obs_output_actual_stop_entry_delay_active(output);
}

static inline bool delay_capturing(const struct obs_output *output)
{
	return obs_output_actual_stop_entry_delay_capturing(output);
}

static inline bool data_active(struct obs_output *output)
{
	return obs_output_actual_stop_entry_data_active(output);
}

static inline void signal_stop(struct obs_output *output)
{
	obs_output_actual_stop_entry_signal_stop(output);
}

static inline void join_end_data_capture_thread(struct obs_output *output)
{
	obs_output_actual_stop_entry_join_end_data_capture(output);
}
