#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h's group that the original
 * end_data_capture_thread() calls, for the C reference's isolated group
 * libobs.ported-output-end-data-capture-threads (#6862).
 * stop_video_encoders(), stop_audio_encoders() and stop_raw_audio() forward
 * to the live adapters of obs-output-end-data-capture-threads-fields.c.h in
 * libobs.core-output, which call the helpers themselves.
 *
 * default_encoded_callback and default_raw_video_callback hold the core
 * group's own addresses, the ones hook_data_capture() connected, read
 * through the same adapters: a forwarder defined here would have an address
 * of its own and disconnect nothing. obs-output-end-data-capture-threads-
 * entry.c.h binds them on the calling thread before each original runs.
 * process_delay and interleave_packets are extern, one address already. */
typedef void (*obs_output_end_capture_threads_raw_video_cb)(void *param, struct video_data *frame);

void obs_output_end_capture_threads_stop_video_encoders(obs_output_t *output, encoded_callback_t encoded_callback);
void obs_output_end_capture_threads_stop_audio_encoders(obs_output_t *output, encoded_callback_t encoded_callback);
void obs_output_end_capture_threads_stop_raw_audio(obs_output_t *output);
encoded_callback_t obs_output_end_capture_threads_default_encoded_callback(void);
obs_output_end_capture_threads_raw_video_cb obs_output_end_capture_threads_default_raw_video_callback(void);

static THREAD_LOCAL encoded_callback_t default_encoded_callback = NULL;
static THREAD_LOCAL obs_output_end_capture_threads_raw_video_cb default_raw_video_callback = NULL;

static inline void end_capture_threads_bind_callbacks(void)
{
	default_encoded_callback = obs_output_end_capture_threads_default_encoded_callback();
	default_raw_video_callback = obs_output_end_capture_threads_default_raw_video_callback();
}

static inline void stop_video_encoders(obs_output_t *output, encoded_callback_t encoded_callback)
{
	obs_output_end_capture_threads_stop_video_encoders(output, encoded_callback);
}

static inline void stop_audio_encoders(obs_output_t *output, encoded_callback_t encoded_callback)
{
	obs_output_end_capture_threads_stop_audio_encoders(output, encoded_callback);
}

static inline void stop_raw_audio(obs_output_t *output)
{
	obs_output_end_capture_threads_stop_raw_audio(output);
}
