#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h that the original
 * obs_output_can_begin_data_capture() calls, for the C reference's isolated
 * group libobs.ported-output-can-begin-data-capture (#6231). They forward to
 * the live adapter obs-output-can-begin-data-capture-fields.c.h in
 * libobs.core-output, which calls the helpers themselves, so the original
 * runs the same code as before. */
bool obs_output_can_begin_data_capture_delay_active(const obs_output_t *output);
bool obs_output_can_begin_data_capture_active(const obs_output_t *output);
void obs_output_can_begin_data_capture_join(const obs_output_t *output);
bool obs_output_can_begin_data_capture_ready(const obs_output_t *output);

static inline bool active(const struct obs_output *output)
{
	return obs_output_can_begin_data_capture_active(output);
}

static inline bool delay_active(const struct obs_output *output)
{
	return obs_output_can_begin_data_capture_delay_active(output);
}

static inline void join_end_data_capture_thread(struct obs_output *output)
{
	obs_output_can_begin_data_capture_join(output);
}

static bool can_begin_data_capture(const struct obs_output *output)
{
	return obs_output_can_begin_data_capture_ready(output);
}
