#include "libobs/build/libobs.pch.h"

/* The encoder steps of obs_encoder_unbind_video() and
 * obs_encoder_rebind_video() (#6166). The Rust core runs them in the
 * original's order; C keeps the fields, the shutdown and the
 * call into encoder_set_video(), so no layout is mirrored. The init
 * mutex has its own guard (obs-encoder-init-lock-fields.c.h, #7706). */
void encoder_set_video(obs_encoder_t *encoder, video_t *video);

int obs_encoder_unbind_video_type(const obs_encoder_t *encoder);
void obs_encoder_unbind_video_shut_down(obs_encoder_t *encoder);
void obs_encoder_unbind_video_set(obs_encoder_t *encoder, video_t *video);

int obs_encoder_unbind_video_type(const obs_encoder_t *encoder)
{
	return (int)encoder->info.type;
}

void obs_encoder_unbind_video_shut_down(obs_encoder_t *encoder)
{
	obs_encoder_shutdown(encoder);
}

void obs_encoder_unbind_video_set(obs_encoder_t *encoder, video_t *video)
{
	encoder_set_video(encoder, video);
}
