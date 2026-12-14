#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust start_audio_encoders(),
 * start_video_encoders(), stop_audio_encoders() and stop_video_encoders()
 * (#6821), an encoded output's encoder starts and stops: whether a slot
 * holds an encoder, and obs_encoder_start() or obs_encoder_stop() on that
 * slot's encoder with the caller's callback and the output. Rust decides
 * which slots run and in which order. Hidden in libobs: not EXPORT.
 *
 * The four are static in obs-output.c.h's unity group, where
 * hook_data_capture() and end_data_capture_thread() call them: the inline
 * forwarders below keep those names, on the hybrid's Rust bodies or the C
 * reference's originals (libobs.ported-output-start-stop-encoders). The
 * callback passes through unchanged, so each stop names the callback its
 * start did. */

void obs_output_start_audio_encoders(struct obs_output *output, encoded_callback_t encoded_callback);
void obs_output_start_video_encoders(struct obs_output *output, encoded_callback_t encoded_callback);
void obs_output_stop_audio_encoders(struct obs_output *output, encoded_callback_t encoded_callback);
void obs_output_stop_video_encoders(struct obs_output *output, encoded_callback_t encoded_callback);

static inline void start_audio_encoders(struct obs_output *output, encoded_callback_t encoded_callback)
{
	obs_output_start_audio_encoders(output, encoded_callback);
}

static inline void start_video_encoders(struct obs_output *output, encoded_callback_t encoded_callback)
{
	obs_output_start_video_encoders(output, encoded_callback);
}

static inline void stop_audio_encoders(obs_output_t *output, encoded_callback_t encoded_callback)
{
	obs_output_stop_audio_encoders(output, encoded_callback);
}

static inline void stop_video_encoders(obs_output_t *output, encoded_callback_t encoded_callback)
{
	obs_output_stop_video_encoders(output, encoded_callback);
}

/* The slot's encoder: video_encoders[idx] or audio_encoders[idx]. Rust
 * keeps idx below MAX_OUTPUT_VIDEO_ENCODERS or MAX_OUTPUT_AUDIO_ENCODERS. */
static inline obs_encoder_t *obs_output_start_stop_encoders_slot(const struct obs_output *output, bool video,
								 size_t idx)
{
	return video ? output->video_encoders[idx] : output->audio_encoders[idx];
}

bool obs_output_start_stop_encoders_has(const struct obs_output *output, bool video, size_t idx);
bool obs_output_start_stop_encoders_has(const struct obs_output *output, bool video, size_t idx)
{
	return obs_output_start_stop_encoders_slot(output, video, idx) != NULL;
}

void obs_output_start_stop_encoders_start(struct obs_output *output, bool video, size_t idx,
					  encoded_callback_t encoded_callback);
void obs_output_start_stop_encoders_start(struct obs_output *output, bool video, size_t idx,
					  encoded_callback_t encoded_callback)
{
	obs_encoder_start(obs_output_start_stop_encoders_slot(output, video, idx), encoded_callback, output);
}

void obs_output_start_stop_encoders_stop(struct obs_output *output, bool video, size_t idx,
					 encoded_callback_t encoded_callback);
void obs_output_start_stop_encoders_stop(struct obs_output *output, bool video, size_t idx,
					 encoded_callback_t encoded_callback)
{
	obs_encoder_stop(obs_output_start_stop_encoders_slot(output, video, idx), encoded_callback, output);
}
