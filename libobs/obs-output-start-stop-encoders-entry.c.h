#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_start_audio_encoders(),
 * obs_output_start_video_encoders(), obs_output_stop_audio_encoders() and
 * obs_output_stop_video_encoders(), which hook_data_capture() and
 * end_data_capture_thread() reach through the forwarders of
 * obs-output-start-stop-encoders-fields.c.h: the original static bodies of
 * obs-output-start-stop-encoders.c.h, later in the same group (#6821). The
 * hybrid's are the Rust ones. */
static inline void start_audio_encoders(struct obs_output *output, encoded_callback_t encoded_callback);
static inline void start_video_encoders(struct obs_output *output, encoded_callback_t encoded_callback);
static inline void stop_audio_encoders(obs_output_t *output, encoded_callback_t encoded_callback);
static inline void stop_video_encoders(obs_output_t *output, encoded_callback_t encoded_callback);
void obs_output_start_audio_encoders(struct obs_output *output, encoded_callback_t encoded_callback);
void obs_output_start_video_encoders(struct obs_output *output, encoded_callback_t encoded_callback);
void obs_output_stop_audio_encoders(struct obs_output *output, encoded_callback_t encoded_callback);
void obs_output_stop_video_encoders(struct obs_output *output, encoded_callback_t encoded_callback);

void obs_output_start_audio_encoders(struct obs_output *output, encoded_callback_t encoded_callback)
{
	start_audio_encoders(output, encoded_callback);
}

void obs_output_start_video_encoders(struct obs_output *output, encoded_callback_t encoded_callback)
{
	start_video_encoders(output, encoded_callback);
}

void obs_output_stop_audio_encoders(struct obs_output *output, encoded_callback_t encoded_callback)
{
	stop_audio_encoders(output, encoded_callback);
}

void obs_output_stop_video_encoders(struct obs_output *output, encoded_callback_t encoded_callback)
{
	stop_video_encoders(output, encoded_callback);
}
