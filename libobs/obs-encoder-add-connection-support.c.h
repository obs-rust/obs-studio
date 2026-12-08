#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-encoder.c.h that the original
 * add_connection() calls, for the C reference's isolated group
 * libobs.ported-encoder-add-connection (#6307). They forward to the live
 * adapter obs-encoder-add-connection-fields.c.h in libobs.core-output, which
 * calls the helpers themselves, so the original runs the same code as
 * before. receive_audio() and receive_video() need no forward: they are not
 * static in obs-encoder.c.h, so the original connects the very callbacks
 * remove_connection() disconnects (the media calls match them by address). */
void obs_encoder_add_connection_entry_audio_info(const obs_encoder_t *encoder, struct audio_convert_info *info);
void obs_encoder_add_connection_entry_video_info(obs_encoder_t *encoder, struct video_scale_info *info);
bool obs_encoder_add_connection_entry_gpu_encode(const obs_encoder_t *encoder);

static inline void get_audio_info(const struct obs_encoder *encoder, struct audio_convert_info *info)
{
	obs_encoder_add_connection_entry_audio_info(encoder, info);
}

static inline void get_video_info(struct obs_encoder *encoder, struct video_scale_info *info)
{
	obs_encoder_add_connection_entry_video_info(encoder, info);
}

static inline bool gpu_encode_available(const struct obs_encoder *encoder)
{
	return obs_encoder_add_connection_entry_gpu_encode(encoder);
}
