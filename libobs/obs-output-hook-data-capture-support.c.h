#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h's group that the original
 * hook_data_capture() calls, for the C reference's isolated group
 * libobs.ported-output-hook-data-capture (#6917). The flag tests are the
 * originals' one-line bodies; reset_packet_data(), preserve_active(), the
 * encoder starts and start_raw_audio() forward to the live adapters of
 * obs-output-hook-data-capture-fields.c.h in libobs.core-output, which call
 * the helpers themselves.
 *
 * default_encoded_callback and default_raw_video_callback hold the core
 * group's own addresses, read through the same adapters: a forwarder defined
 * here would have an address of its own, and end_data_capture_thread()
 * would later disconnect a callback the capture never connected.
 * obs-output-hook-data-capture-entry.c.h binds them on the calling thread
 * before the original runs. process_delay and interleave_packets are
 * extern, one address already. */
typedef void (*obs_output_hook_data_capture_raw_video_cb)(void *param, struct video_data *frame);

void obs_output_hook_data_capture_reset_packet_data(obs_output_t *output);
bool obs_output_hook_data_capture_preserve_active(struct obs_output *output);
void obs_output_hook_data_capture_start_audio_encoders(obs_output_t *output, encoded_callback_t encoded_callback);
void obs_output_hook_data_capture_start_video_encoders(obs_output_t *output, encoded_callback_t encoded_callback);
void obs_output_hook_data_capture_start_raw_audio(obs_output_t *output);
encoded_callback_t obs_output_hook_data_capture_default_encoded_callback(void);
obs_output_hook_data_capture_raw_video_cb obs_output_hook_data_capture_default_raw_video_callback(void);

static THREAD_LOCAL encoded_callback_t default_encoded_callback = NULL;
static THREAD_LOCAL obs_output_hook_data_capture_raw_video_cb default_raw_video_callback = NULL;

static inline void hook_data_capture_bind_callbacks(void)
{
	default_encoded_callback = obs_output_hook_data_capture_default_encoded_callback();
	default_raw_video_callback = obs_output_hook_data_capture_default_raw_video_callback();
}

static inline bool flag_encoded(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_ENCODED) != 0;
}

static inline bool flag_video(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_VIDEO) != 0;
}

static inline bool flag_audio(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_AUDIO) != 0;
}

static inline void reset_packet_data(obs_output_t *output)
{
	obs_output_hook_data_capture_reset_packet_data(output);
}

static inline bool preserve_active(struct obs_output *output)
{
	return obs_output_hook_data_capture_preserve_active(output);
}

static inline void start_audio_encoders(struct obs_output *output, encoded_callback_t encoded_callback)
{
	obs_output_hook_data_capture_start_audio_encoders(output, encoded_callback);
}

static inline void start_video_encoders(struct obs_output *output, encoded_callback_t encoded_callback)
{
	obs_output_hook_data_capture_start_video_encoders(output, encoded_callback);
}

static inline void start_raw_audio(obs_output_t *output)
{
	obs_output_hook_data_capture_start_raw_audio(output);
}
