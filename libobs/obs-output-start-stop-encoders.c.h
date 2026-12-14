#include "libobs/build/libobs.pch.h"

/* An encoded output's encoder starts and stops: start_audio_encoders() and
 * start_video_encoders() start each encoder the output holds with the
 * capture's callback, and stop_audio_encoders() and stop_video_encoders()
 * stop the same ones with the same callback (#6821). Moved verbatim out of
 * obs-output.c.h. */

static inline void start_audio_encoders(struct obs_output *output, encoded_callback_t encoded_callback)
{
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (output->audio_encoders[i]) {
			obs_encoder_start(output->audio_encoders[i], encoded_callback, output);
		}
	}
}

static inline void start_video_encoders(struct obs_output *output, encoded_callback_t encoded_callback)
{
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (output->video_encoders[i]) {
			obs_encoder_start(output->video_encoders[i], encoded_callback, output);
		}
	}
}

static inline void stop_audio_encoders(obs_output_t *output, encoded_callback_t encoded_callback)
{
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		obs_encoder_t *audio = output->audio_encoders[i];
		if (audio)
			obs_encoder_stop(audio, encoded_callback, output);
	}
}

static inline void stop_video_encoders(obs_output_t *output, encoded_callback_t encoded_callback)
{
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		obs_encoder_t *video = output->video_encoders[i];
		if (video)
			obs_encoder_stop(video, encoded_callback, output);
	}
}
