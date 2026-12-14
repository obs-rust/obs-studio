#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_start_raw_audio() and
 * obs_output_stop_raw_audio(), which hook_data_capture() and
 * end_data_capture_thread() reach through the forwarders of
 * obs-output-start-stop-raw-audio-fields.c.h: the original static
 * start_raw_audio() and stop_raw_audio() of
 * obs-output-start-stop-raw-audio.c.h, later in the same group (#6812).
 * The hybrid's are the Rust ones. */
static inline void start_raw_audio(obs_output_t *output);
static inline void stop_raw_audio(obs_output_t *output);
void obs_output_start_raw_audio(struct obs_output *output);
void obs_output_stop_raw_audio(struct obs_output *output);

void obs_output_start_raw_audio(struct obs_output *output)
{
	start_raw_audio(output);
}

void obs_output_stop_raw_audio(struct obs_output *output)
{
	stop_raw_audio(output);
}
