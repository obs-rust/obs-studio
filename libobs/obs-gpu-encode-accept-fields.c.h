#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_gpu_encode_accept() (#7706), which
 * gpu_encode_thread() asks for each encoder and frame: the failed flag, the strong
 * reference to a paired encoder, video_pause_check(), the divisor counter,
 * handle_encoder_group_reconfigure_request() and the requested settings update. Rust
 * decides which are used and in which order. The group, the pairing and start times,
 * and the timebase and divisor have their own owners (obs-encoder-group-fields.c.h,
 * obs-encoder-timing-fields.c.h, obs-encoder-timebase-fields.c.h). Hidden in libobs:
 * not EXPORT. */

void handle_encoder_group_reconfigure_request(obs_encoder_t *encoder);

bool obs_gpu_encode_accept_failed(const obs_encoder_t *encoder);
bool obs_gpu_encode_accept_failed(const obs_encoder_t *encoder)
{
	return os_atomic_load_bool(&encoder->gpu_encode_failed);
}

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

uint32_t obs_gpu_encode_accept_counter(const obs_encoder_t *encoder);
uint32_t obs_gpu_encode_accept_counter(const obs_encoder_t *encoder)
{
	return encoder->frame_rate_divisor_counter;
}

void obs_gpu_encode_accept_set_counter(obs_encoder_t *encoder, uint32_t counter);
void obs_gpu_encode_accept_set_counter(obs_encoder_t *encoder, uint32_t counter)
{
	encoder->frame_rate_divisor_counter = counter;
}

void obs_gpu_encode_accept_group_reconfigure(obs_encoder_t *encoder);
void obs_gpu_encode_accept_group_reconfigure(obs_encoder_t *encoder)
{
	handle_encoder_group_reconfigure_request(encoder);
}

bool obs_gpu_encode_accept_reconfigure_requested(const obs_encoder_t *encoder);
bool obs_gpu_encode_accept_reconfigure_requested(const obs_encoder_t *encoder)
{
	return encoder->reconfigure_requested;
}

void obs_gpu_encode_accept_clear_reconfigure(obs_encoder_t *encoder);
void obs_gpu_encode_accept_clear_reconfigure(obs_encoder_t *encoder)
{
	encoder->reconfigure_requested = false;
}

/* Timed for the source profiler (#6085), outside the encode time. */
void obs_gpu_encode_accept_update(obs_encoder_t *encoder);
void obs_gpu_encode_accept_update(obs_encoder_t *encoder)
{
	const uint64_t start = obs_settings_profiler_begin();
	encoder->info.update(encoder->context.data, encoder->context.settings);
	obs_encoder_settings_profiler_end(encoder, SOURCE_PROFILER_SETTINGS_UPDATE, start);
}
