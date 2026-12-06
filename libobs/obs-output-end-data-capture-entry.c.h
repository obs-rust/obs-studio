#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_end_data_capture_with_signal(), which the live
 * adapter obs-output-end-data-capture-fields.c.h calls for
 * obs_output_signal_stop()'s reconnect: the original
 * obs_output_end_data_capture_internal() of obs-output-end-data-capture.c.h,
 * later in the same group (#6248). The hybrid's is the Rust one. */
static void obs_output_end_data_capture_internal(obs_output_t *output, bool signal);
void obs_output_end_data_capture_with_signal(obs_output_t *output, bool signal);

void obs_output_end_data_capture_with_signal(obs_output_t *output, bool signal)
{
	obs_output_end_data_capture_internal(output, signal);
}
