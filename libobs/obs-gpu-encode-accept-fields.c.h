#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_gpu_encode_accept() (#7706), which
 * gpu_encode_thread() asks for each encoder and frame: the strong reference to a paired
 * encoder, video_pause_check(), handle_encoder_group_reconfigure_request() and the
 * settings update. Rust decides which are used and in which order. The fields have their
 * own owners (obs-encoder-group-fields.c.h, obs-encoder-timing-fields.c.h,
 * obs-encoder-timebase-fields.c.h, obs-encoder-loop-state-fields.c.h). Hidden in
 * libobs: not EXPORT. */

void handle_encoder_group_reconfigure_request(obs_encoder_t *encoder);

/* A strong reference to a paired encoder, or NULL when it is gone. */
obs_encoder_t *obs_gpu_encode_accept_paired_get(obs_weak_encoder_t *paired);
obs_encoder_t *obs_gpu_encode_accept_paired_get(obs_weak_encoder_t *paired)
{
	return obs_weak_encoder_get_encoder(paired);
}

void obs_gpu_encode_accept_paired_release(obs_encoder_t *paired);
void obs_gpu_encode_accept_paired_release(obs_encoder_t *paired)
{
	obs_encoder_release(paired);
}

bool obs_gpu_encode_accept_pause_check(obs_encoder_t *encoder, uint64_t timestamp);
bool obs_gpu_encode_accept_pause_check(obs_encoder_t *encoder, uint64_t timestamp)
{
	return video_pause_check(&encoder->pause, timestamp);
}

void obs_gpu_encode_accept_group_reconfigure(obs_encoder_t *encoder);
void obs_gpu_encode_accept_group_reconfigure(obs_encoder_t *encoder)
{
	handle_encoder_group_reconfigure_request(encoder);
}

/* Timed for the source profiler (#6085), outside the encode time. */
void obs_gpu_encode_accept_update(obs_encoder_t *encoder);
void obs_gpu_encode_accept_update(obs_encoder_t *encoder)
{
	const uint64_t start = obs_settings_profiler_begin();
	encoder->info.update(encoder->context.data, encoder->context.settings);
	obs_encoder_settings_profiler_end(encoder, SOURCE_PROFILER_SETTINGS_UPDATE, start);
}
