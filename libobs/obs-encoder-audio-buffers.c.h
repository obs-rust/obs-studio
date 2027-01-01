#include "libobs/build/libobs.pch.h"

void obs_encoder_audio_buffers_free(struct obs_encoder_audio_buffers_view *view)
{
	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		deque_free(&view->input[i]);
		bfree(view->output[i]);
		view->output[i] = NULL;
	}
}

void obs_encoder_audio_buffers_reset(struct obs_encoder_audio_buffers_view *view)
{
	obs_encoder_audio_buffers_free(view);
	for (size_t i = 0; i < view->encoder->planes; i++)
		view->output[i] = bmalloc(view->encoder->framesize_bytes);
}

void obs_encoder_audio_buffers_initialize(struct obs_encoder_audio_buffers_view *view, uint32_t rate,
					  enum audio_format format, enum speaker_layout speakers)
{
	struct obs_encoder *encoder = view->encoder;
	encoder->samplerate = rate;
	encoder->planes = get_audio_planes(format, speakers);
	encoder->blocksize = get_audio_size(format, speakers, 1);
	encoder->framesize = view->frame_size(view->context);
	encoder->framesize_bytes = encoder->blocksize * encoder->framesize;
	obs_encoder_audio_buffers_reset(view);
}
