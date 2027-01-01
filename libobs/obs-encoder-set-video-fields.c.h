#include "libobs/build/libobs.pch.h"

/* The encoder steps of obs_encoder_set_video() and encoder_set_video()
 * (#6153). The Rust core runs them in the original's order; C keeps the
 * NULL check and its diagnostic, the fields, the name lookup and the video
 * output calls, so no layout is mirrored. The timebase and the
 * divisor have their own owner (obs-encoder-timebase-fields.c.h, #7706). */
bool obs_encoder_set_video_valid(obs_encoder_t *encoder);
int obs_encoder_set_video_type(const obs_encoder_t *encoder);
bool obs_encoder_set_video_active(const obs_encoder_t *encoder);
bool obs_encoder_set_video_initialized(const obs_encoder_t *encoder);
const char *obs_encoder_set_video_name(const obs_encoder_t *encoder);
bool obs_encoder_set_video_has_override(const obs_encoder_t *encoder);
void obs_encoder_set_video_free_override(obs_encoder_t *encoder);
void obs_encoder_set_video_fps(video_t *video, uint32_t *fps_num, uint32_t *fps_den);
void obs_encoder_set_video_media(obs_encoder_t *encoder, video_t *video);
void obs_encoder_set_video_create_override(obs_encoder_t *encoder, video_t *video, uint32_t divisor);

bool obs_encoder_set_video_valid(obs_encoder_t *encoder)
{
	return obs_encoder_valid(encoder, "obs_encoder_set_video");
}

int obs_encoder_set_video_type(const obs_encoder_t *encoder)
{
	return (int)encoder->info.type;
}

bool obs_encoder_set_video_active(const obs_encoder_t *encoder)
{
	return os_atomic_load_bool(&encoder->active);
}

bool obs_encoder_set_video_initialized(const obs_encoder_t *encoder)
{
	return encoder->initialized;
}

const char *obs_encoder_set_video_name(const obs_encoder_t *encoder)
{
	return obs_encoder_get_name(encoder);
}

bool obs_encoder_set_video_has_override(const obs_encoder_t *encoder)
{
	return encoder->fps_override != NULL;
}

void obs_encoder_set_video_free_override(obs_encoder_t *encoder)
{
	video_output_free_frame_rate_divisor(encoder->fps_override);
	encoder->fps_override = NULL;
}

void obs_encoder_set_video_fps(video_t *video, uint32_t *fps_num, uint32_t *fps_den)
{
	const struct video_output_info *voi = video_output_get_info(video);
	*fps_num = voi->fps_num;
	*fps_den = voi->fps_den;
}

void obs_encoder_set_video_media(obs_encoder_t *encoder, video_t *video)
{
	encoder->media = video;
}

void obs_encoder_set_video_create_override(obs_encoder_t *encoder, video_t *video, uint32_t divisor)
{
	encoder->fps_override = video_output_create_with_frame_rate_divisor(video, divisor);
}
