#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h that the original
 * obs_output_end_data_capture_internal() calls, for the C reference's isolated
 * group libobs.ported-output-end-data-capture (#6248). Each forwards to the
 * live adapter obs-output-end-data-capture-fields.c.h in libobs.core-output,
 * which calls the helper itself, so the original runs the same code as
 * before. The two thread bodies run on the thread the original starts. */
bool obs_output_end_data_capture_entry_active(const obs_output_t *output);
bool obs_output_end_data_capture_entry_data_active(obs_output_t *output);
bool obs_output_end_data_capture_entry_delay_active(const obs_output_t *output);
bool obs_output_end_data_capture_entry_data_capture_ending(const obs_output_t *output);
void obs_output_end_data_capture_entry_join_end_thread(obs_output_t *output);
void obs_output_end_data_capture_entry_stop_params(obs_output_t *output, struct calldata *params);
void obs_output_end_data_capture_entry_signal_stop(obs_output_t *output, struct calldata *params);
void obs_output_end_data_capture_entry_log_frame_info(obs_output_t *output);
void obs_output_end_data_capture_entry_run_end_thread(obs_output_t *output);
void obs_output_end_data_capture_entry_run_shutdown_thread(obs_output_t *output);

static inline bool active(const struct obs_output *output)
{
	return obs_output_end_data_capture_entry_active(output);
}

static inline bool delay_active(const struct obs_output *output)
{
	return obs_output_end_data_capture_entry_delay_active(output);
}

static inline bool data_active(struct obs_output *output)
{
	return obs_output_end_data_capture_entry_data_active(output);
}

static inline bool data_capture_ending(const struct obs_output *output)
{
	return obs_output_end_data_capture_entry_data_capture_ending(output);
}

static inline void join_end_data_capture_thread(struct obs_output *output)
{
	obs_output_end_data_capture_entry_join_end_thread(output);
}

static inline void stop_params_init(struct obs_output *output, struct calldata *params)
{
	obs_output_end_data_capture_entry_stop_params(output, params);
}

static inline void signal_stop_params(struct obs_output *output, struct calldata *params)
{
	obs_output_end_data_capture_entry_signal_stop(output, params);
}

static void log_frame_info(struct obs_output *output)
{
	obs_output_end_data_capture_entry_log_frame_info(output);
}

static void *end_data_capture_thread(void *data)
{
	obs_output_end_data_capture_entry_run_end_thread(data);
	return NULL;
}

static void *shutdown_unstarted_encoders_thread(void *data)
{
	obs_output_end_data_capture_entry_run_shutdown_thread(data);
	return NULL;
}
