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

	pthread_mutex_lock(&video->gpu_encoder_lifecycle_mutex);
	while (video->gpu_encoder_tearing_down) {
		if (pthread_cond_wait(&video->gpu_encoder_teardown_cond, &video->gpu_encoder_lifecycle_mutex) != 0) {
			blog(LOG_ERROR, "Could not wait for GPU encoder teardown");
			pthread_mutex_unlock(&video->gpu_encoder_lifecycle_mutex);
			os_atomic_dec_long(&video->gpu_encoder_active);
			return false;
		}
	}

	/* Pool creation lock order: lifecycle -> graphics -> gpu_encoder_mutex. */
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
	pthread_mutex_unlock(&video->gpu_encoder_lifecycle_mutex);
	if (!success)
		os_atomic_dec_long(&video->gpu_encoder_active);

	return success;
}

void stop_gpu_encode(obs_encoder_t *encoder)
{
	struct obs_core_video_mix *video = get_mix_for_video(encoder->media);
	bool call_free = false;

	pthread_mutex_lock(&video->gpu_encoder_lifecycle_mutex);
	if (video->gpu_encoder_tearing_down) {
		/* A concurrent stop already removed the last encoder and owns teardown. */
		pthread_mutex_unlock(&video->gpu_encoder_lifecycle_mutex);
		return;
	}

	pthread_mutex_lock(&video->gpu_encoder_mutex);
	da_erase_item(video->gpu_encoders, &encoder);
	if (!video->gpu_encoders.num) {
		call_free = true;
		video->gpu_encoder_tearing_down = true;
	} else {
		/* Keep the pool, and the pin on the mix, until this wait is over
		 * (#7093, #7191): otherwise the last stop can free the pool, and
		 * destroy gpu_encode_signal, before this stop waits on it. */
		video->gpu_encoder_stop_waiters++;
	}
	video_output_dec_texture_encoders(video->video);
	pthread_mutex_unlock(&video->gpu_encoder_mutex);
	/* Keep starts out while draining, but never hold lifecycle across the worker wait. */
	pthread_mutex_unlock(&video->gpu_encoder_lifecycle_mutex);

	obs_gpu_encode_signal_wait_idle(video->gpu_encode_signal);

	if (!call_free) {
		pthread_mutex_lock(&video->gpu_encoder_lifecycle_mutex);
		if (--video->gpu_encoder_stop_waiters == 0 &&
		    pthread_cond_broadcast(&video->gpu_encoder_teardown_cond) != 0)
			blog(LOG_ERROR, "Could not wake GPU encoder starts after teardown");
		pthread_mutex_unlock(&video->gpu_encoder_lifecycle_mutex);
		os_atomic_dec_long(&video->gpu_encoder_active);
		return;
	}

	{
		/* No stop may still be about to wait on the pool's event. */
		pthread_mutex_lock(&video->gpu_encoder_lifecycle_mutex);
		while (video->gpu_encoder_stop_waiters != 0) {
			if (pthread_cond_wait(&video->gpu_encoder_teardown_cond, &video->gpu_encoder_lifecycle_mutex) !=
			    0) {
				blog(LOG_ERROR, "Could not wait for GPU encoder teardown");
				break;
			}
		}
		pthread_mutex_unlock(&video->gpu_encoder_lifecycle_mutex);

		stop_gpu_encoding_thread(video);

		obs_enter_graphics();
		pthread_mutex_lock(&video->gpu_encoder_mutex);
		free_gpu_encoding(video);
		pthread_mutex_unlock(&video->gpu_encoder_mutex);
		obs_leave_graphics();

		pthread_mutex_lock(&video->gpu_encoder_lifecycle_mutex);
		video->gpu_encoder_tearing_down = false;
		int broadcast_ret = pthread_cond_broadcast(&video->gpu_encoder_teardown_cond);
		if (broadcast_ret != 0)
			blog(LOG_ERROR, "Could not wake GPU encoder starts after teardown");
		pthread_mutex_unlock(&video->gpu_encoder_lifecycle_mutex);
		/* Keep obs_reset_video() out through the final lifecycle-mutex access. */
		os_atomic_dec_long(&video->gpu_encoder_active);
	}
}
