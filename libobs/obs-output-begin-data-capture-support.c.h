#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h that the original
 * obs_output_begin_data_capture_internal() calls, for the C reference's
 * isolated group libobs.ported-output-begin-data-capture (#6261). Each
 * forwards to the live adapter obs-output-begin-data-capture-fields.c.h in
 * libobs.core-output, which calls the helper itself, so the original runs the
 * same code as before. */
bool obs_output_begin_data_capture_entry_active(const obs_output_t *output);
bool obs_output_begin_data_capture_entry_reconnecting(const obs_output_t *output);
bool obs_output_begin_data_capture_entry_delay_active(const obs_output_t *output);
bool obs_output_begin_data_capture_entry_begin_delayed(obs_output_t *output);
void obs_output_begin_data_capture_entry_reset_raw(obs_output_t *output);
bool obs_output_begin_data_capture_entry_can_begin(const obs_output_t *output);
void obs_output_begin_data_capture_entry_pair(obs_output_t *output);
void obs_output_begin_data_capture_entry_hook(obs_output_t *output);
void obs_output_begin_data_capture_entry_batch_size(obs_output_t *output);
void obs_output_begin_data_capture_entry_signal_start(obs_output_t *output);
void obs_output_begin_data_capture_entry_signal_reconnect_success(obs_output_t *output);

static inline bool active(const struct obs_output *output)
{
	return obs_output_begin_data_capture_entry_active(output);
}

static inline bool reconnecting(const struct obs_output *output)
{
	return obs_output_begin_data_capture_entry_reconnecting(output);
}

static inline bool delay_active(const struct obs_output *output)
{
	return obs_output_begin_data_capture_entry_delay_active(output);
}

static bool begin_delayed_capture(obs_output_t *output)
{
	return obs_output_begin_data_capture_entry_begin_delayed(output);
}

static void reset_raw_output(obs_output_t *output)
{
	obs_output_begin_data_capture_entry_reset_raw(output);
}

static bool can_begin_data_capture(const struct obs_output *output)
{
	return obs_output_begin_data_capture_entry_can_begin(output);
}

static inline void pair_encoders(obs_output_t *output)
{
	obs_output_begin_data_capture_entry_pair(output);
}

static void hook_data_capture(struct obs_output *output)
{
	obs_output_begin_data_capture_entry_hook(output);
}

static void calculate_batch_size(struct obs_output *output)
{
	obs_output_begin_data_capture_entry_batch_size(output);
}

static inline void signal_start(struct obs_output *output)
{
	obs_output_begin_data_capture_entry_signal_start(output);
}

static inline void signal_reconnect_success(struct obs_output *output)
{
	obs_output_begin_data_capture_entry_signal_reconnect_success(output);
}
