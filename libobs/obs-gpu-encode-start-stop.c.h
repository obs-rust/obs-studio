#include "libobs/build/libobs.pch.h"

extern bool init_gpu_encoding(struct obs_core_video_mix *video);
extern void stop_gpu_encoding_thread(struct obs_core_video_mix *video);
extern void free_gpu_encoding(struct obs_core_video_mix *video);

bool start_gpu_encode(obs_encoder_t *encoder)
{
	struct obs_core_video_mix *video = get_mix_for_video(encoder->media);
	bool success = true;
	if (!video)
		return false;

	/* Pin the mix through pool initialization and any teardown-condition wait. */
	os_atomic_inc_long(&video->gpu_encoder_active);

	obs_gpu_encode_gate_lock(video->gpu_encode_gate);
	while (obs_gpu_encode_gate_tearing_down(video->gpu_encode_gate)) {
		if (!obs_gpu_encode_gate_wait(video->gpu_encode_gate)) {
			blog(LOG_ERROR, "Could not wait for GPU encoder teardown");
			obs_gpu_encode_gate_unlock(video->gpu_encode_gate);
			os_atomic_dec_long(&video->gpu_encoder_active);
			return false;
		}
	}

	/* Pool creation lock order: gate -> graphics -> gpu_encoder_mutex. */
	obs_enter_graphics();
	pthread_mutex_lock(&video->gpu_encoder_mutex);

	if (!video->gpu_encoders.num)
		success = init_gpu_encoding(video);
	if (success)
		da_push_back(video->gpu_encoders, &encoder);
	else
		free_gpu_encoding(video);

	pthread_mutex_unlock(&video->gpu_encoder_mutex);
	obs_leave_graphics();

	if (success) {
		video_output_inc_texture_encoders(video->video);
	}
	obs_gpu_encode_gate_unlock(video->gpu_encode_gate);
	if (!success)
		os_atomic_dec_long(&video->gpu_encoder_active);

	return success;
}

void stop_gpu_encode(obs_encoder_t *encoder)
{
	struct obs_core_video_mix *video = get_mix_for_video(encoder->media);
	bool call_free = false;

	obs_gpu_encode_gate_lock(video->gpu_encode_gate);
	if (obs_gpu_encode_gate_tearing_down(video->gpu_encode_gate)) {
		/* A concurrent stop already removed the last encoder and owns teardown. */
		obs_gpu_encode_gate_unlock(video->gpu_encode_gate);
		return;
	}

	pthread_mutex_lock(&video->gpu_encoder_mutex);
	da_erase_item(video->gpu_encoders, &encoder);
	if (!video->gpu_encoders.num) {
		call_free = true;
		obs_gpu_encode_gate_set_tearing_down(video->gpu_encode_gate, true);
	} else {
		/* Keep the pool, and the pin on the mix, until this wait is over
		 * (#7093, #7191): otherwise the last stop can free the pool, and
		 * destroy gpu_encode_signal, before this stop waits on it. */
		obs_gpu_encode_gate_add_waiter(video->gpu_encode_gate);
	}
	video_output_dec_texture_encoders(video->video);
	pthread_mutex_unlock(&video->gpu_encoder_mutex);
	/* Keep starts out while draining, but never hold the gate across the worker wait. */
	obs_gpu_encode_gate_unlock(video->gpu_encode_gate);

	obs_gpu_encode_signal_wait_idle(video->gpu_encode_signal);

	if (!call_free) {
		obs_gpu_encode_gate_lock(video->gpu_encode_gate);
		if (obs_gpu_encode_gate_remove_waiter(video->gpu_encode_gate) &&
		    !obs_gpu_encode_gate_wake(video->gpu_encode_gate))
			blog(LOG_ERROR, "Could not wake GPU encoder starts after teardown");
		obs_gpu_encode_gate_unlock(video->gpu_encode_gate);
		os_atomic_dec_long(&video->gpu_encoder_active);
		return;
	}

	{
		/* No stop may still be about to wait on the pool's event. */
		obs_gpu_encode_gate_lock(video->gpu_encode_gate);
		while (obs_gpu_encode_gate_has_waiters(video->gpu_encode_gate)) {
			if (!obs_gpu_encode_gate_wait(video->gpu_encode_gate)) {
				blog(LOG_ERROR, "Could not wait for GPU encoder teardown");
				break;
			}
		}
		obs_gpu_encode_gate_unlock(video->gpu_encode_gate);

		stop_gpu_encoding_thread(video);

		obs_enter_graphics();
		pthread_mutex_lock(&video->gpu_encoder_mutex);
		free_gpu_encoding(video);
		pthread_mutex_unlock(&video->gpu_encoder_mutex);
		obs_leave_graphics();

		obs_gpu_encode_gate_lock(video->gpu_encode_gate);
		obs_gpu_encode_gate_set_tearing_down(video->gpu_encode_gate, false);
		if (!obs_gpu_encode_gate_wake(video->gpu_encode_gate))
			blog(LOG_ERROR, "Could not wake GPU encoder starts after teardown");
		obs_gpu_encode_gate_unlock(video->gpu_encode_gate);
		/* Keep obs_reset_video() out through the final gate access. */
		os_atomic_dec_long(&video->gpu_encoder_active);
	}
}
