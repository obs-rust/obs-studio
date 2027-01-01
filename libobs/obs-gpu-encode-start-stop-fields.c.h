#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust start_gpu_encode() / stop_gpu_encode(): each
 * one step the original took on the encoder's mix, with the same call and the
 * same field. The mix and encoder layouts, the encoder mutex, the GPU
 * encoding pool and the log stay in C, the teardown gate is Rust's (#7707),
 * and Rust decides the order. */
extern bool init_gpu_encoding(struct obs_core_video_mix *video);
extern void stop_gpu_encoding_thread(struct obs_core_video_mix *video);
extern void free_gpu_encoding(struct obs_core_video_mix *video);

void *obs_gpu_encode_encoder_media(obs_encoder_t *encoder);
void *obs_gpu_encode_encoder_media(obs_encoder_t *encoder)
{
	return encoder->media;
}

void obs_gpu_encode_pin(struct obs_core_video_mix *video);
void obs_gpu_encode_pin(struct obs_core_video_mix *video)
{
	os_atomic_inc_long(&video->gpu_encoder_active);
}

void obs_gpu_encode_unpin(struct obs_core_video_mix *video);
void obs_gpu_encode_unpin(struct obs_core_video_mix *video)
{
	os_atomic_dec_long(&video->gpu_encoder_active);
}

void obs_gpu_encode_lifecycle_lock(struct obs_core_video_mix *video);
void obs_gpu_encode_lifecycle_lock(struct obs_core_video_mix *video)
{
	obs_gpu_encode_gate_lock(video->gpu_encode_gate);
}

void obs_gpu_encode_lifecycle_unlock(struct obs_core_video_mix *video);
void obs_gpu_encode_lifecycle_unlock(struct obs_core_video_mix *video)
{
	obs_gpu_encode_gate_unlock(video->gpu_encode_gate);
}

bool obs_gpu_encode_tearing_down(struct obs_core_video_mix *video);
bool obs_gpu_encode_tearing_down(struct obs_core_video_mix *video)
{
	return obs_gpu_encode_gate_tearing_down(video->gpu_encode_gate);
}

void obs_gpu_encode_set_tearing_down(struct obs_core_video_mix *video, bool tearing_down);
void obs_gpu_encode_set_tearing_down(struct obs_core_video_mix *video, bool tearing_down)
{
	obs_gpu_encode_gate_set_tearing_down(video->gpu_encode_gate, tearing_down);
}

/* True when the wait returned 0. */
bool obs_gpu_encode_teardown_wait(struct obs_core_video_mix *video);
bool obs_gpu_encode_teardown_wait(struct obs_core_video_mix *video)
{
	return obs_gpu_encode_gate_wait(video->gpu_encode_gate);
}

/* True when the broadcast returned 0. */
bool obs_gpu_encode_teardown_broadcast(struct obs_core_video_mix *video);
bool obs_gpu_encode_teardown_broadcast(struct obs_core_video_mix *video)
{
	return obs_gpu_encode_gate_wake(video->gpu_encode_gate);
}

void obs_gpu_encode_log_wait_failed(void);
void obs_gpu_encode_log_wait_failed(void)
{
	blog(LOG_ERROR, "Could not wait for GPU encoder teardown");
}

void obs_gpu_encode_log_broadcast_failed(void);
void obs_gpu_encode_log_broadcast_failed(void)
{
	blog(LOG_ERROR, "Could not wake GPU encoder starts after teardown");
}

void obs_gpu_encode_enter_graphics(void);
void obs_gpu_encode_enter_graphics(void)
{
	obs_enter_graphics();
}

void obs_gpu_encode_leave_graphics(void);
void obs_gpu_encode_leave_graphics(void)
{
	obs_leave_graphics();
}

void obs_gpu_encode_encoders_lock(struct obs_core_video_mix *video);
void obs_gpu_encode_encoders_lock(struct obs_core_video_mix *video)
{
	pthread_mutex_lock(&video->gpu_encoder_mutex);
}

void obs_gpu_encode_encoders_unlock(struct obs_core_video_mix *video);
void obs_gpu_encode_encoders_unlock(struct obs_core_video_mix *video)
{
	pthread_mutex_unlock(&video->gpu_encoder_mutex);
}

size_t obs_gpu_encode_encoder_count(struct obs_core_video_mix *video);
size_t obs_gpu_encode_encoder_count(struct obs_core_video_mix *video)
{
	return video->gpu_encoders.num;
}

void obs_gpu_encode_push_encoder(struct obs_core_video_mix *video, obs_encoder_t *encoder);
void obs_gpu_encode_push_encoder(struct obs_core_video_mix *video, obs_encoder_t *encoder)
{
	da_push_back(video->gpu_encoders, &encoder);
}

void obs_gpu_encode_erase_encoder(struct obs_core_video_mix *video, obs_encoder_t *encoder);
void obs_gpu_encode_erase_encoder(struct obs_core_video_mix *video, obs_encoder_t *encoder)
{
	da_erase_item(video->gpu_encoders, &encoder);
}

bool obs_gpu_encode_init_pool(struct obs_core_video_mix *video);
bool obs_gpu_encode_init_pool(struct obs_core_video_mix *video)
{
	return init_gpu_encoding(video);
}

void obs_gpu_encode_free_pool(struct obs_core_video_mix *video);
void obs_gpu_encode_free_pool(struct obs_core_video_mix *video)
{
	free_gpu_encoding(video);
}

void obs_gpu_encode_stop_thread(struct obs_core_video_mix *video);
void obs_gpu_encode_stop_thread(struct obs_core_video_mix *video)
{
	stop_gpu_encoding_thread(video);
}

void obs_gpu_encode_textures_inc(struct obs_core_video_mix *video);
void obs_gpu_encode_textures_inc(struct obs_core_video_mix *video)
{
	video_output_inc_texture_encoders(video->video);
}

void obs_gpu_encode_textures_dec(struct obs_core_video_mix *video);
void obs_gpu_encode_textures_dec(struct obs_core_video_mix *video)
{
	video_output_dec_texture_encoders(video->video);
}

/* A stop that is not the last waits on the pool (#7093); under the
 * gate. */
void obs_gpu_encode_add_waiter(struct obs_core_video_mix *video);
void obs_gpu_encode_add_waiter(struct obs_core_video_mix *video)
{
	obs_gpu_encode_gate_add_waiter(video->gpu_encode_gate);
}

/* Its wait is over; true when no stop waits any more. Under the gate. */
bool obs_gpu_encode_remove_waiter(struct obs_core_video_mix *video);
bool obs_gpu_encode_remove_waiter(struct obs_core_video_mix *video)
{
	return obs_gpu_encode_gate_remove_waiter(video->gpu_encode_gate);
}

/* Whether a stop still waits on the pool; under the gate. */
bool obs_gpu_encode_has_waiters(struct obs_core_video_mix *video);
bool obs_gpu_encode_has_waiters(struct obs_core_video_mix *video)
{
	return obs_gpu_encode_gate_has_waiters(video->gpu_encode_gate);
}

void obs_gpu_encode_wait_inactive(struct obs_core_video_mix *video);
void obs_gpu_encode_wait_inactive(struct obs_core_video_mix *video)
{
	obs_gpu_encode_signal_wait_idle(video->gpu_encode_signal);
}
