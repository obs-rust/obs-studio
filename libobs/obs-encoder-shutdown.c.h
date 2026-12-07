#include "libobs/build/libobs.pch.h"

/* obs_encoder_shutdown(), which the initializer, remove_connection(),
 * obs_encoder_shutdown_unstarted() and obs_encoder_unbind_video() call to
 * destroy an encoder's plugin instance (#6274). */
void encoder_set_video(obs_encoder_t *encoder, video_t *video);

/**
 * free video mix if it's an encoder only video mix
 * see `maybe_set_up_gpu_rescale`
 */
static void maybe_clear_encoder_core_video_mix(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&obs->video.mixes_mutex);
	for (size_t i = 0; i < obs->video.mixes.num; i++) {
		struct obs_core_video_mix *mix = obs->video.mixes.array[i];
		const enum obs_encoder_gpu_rescale_release step =
			obs_encoder_gpu_rescale_release_step(mix->video == encoder->media, mix->encoder_only_mix);
		if (step == OBS_ENCODER_GPU_RESCALE_RELEASE_SKIP)
			continue;

		if (step == OBS_ENCODER_GPU_RESCALE_RELEASE_STOP)
			break;

		bool last;
		encoder_set_video(encoder, encoder->original_video);
		mix->encoder_refs = obs_encoder_gpu_rescale_release_refs(mix->encoder_refs, &last);
		if (last) {
			da_erase(obs->video.mixes, i);
			obs_free_video_mix(mix);
		}
	}
	pthread_mutex_unlock(&obs->video.mixes_mutex);
}

void obs_encoder_shutdown(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->init_mutex);
	if (encoder->context.data) {
		encoder->info.destroy(encoder->context.data);
		encoder->context.data = NULL;
		os_atomic_set_bool(&encoder->first_received, false);
		encoder->offset_usec = 0;
		os_atomic_set_bool(&encoder->start_ts_set, false);
		encoder->start_ts = 0;
		encoder->frame_rate_divisor_counter = 0;
		os_atomic_set_bool(&encoder->gpu_encode_failed, false);
		maybe_clear_encoder_core_video_mix(encoder);

		for (size_t i = 0; i < encoder->paired_encoders.num; i++) {
			obs_weak_encoder_release(encoder->paired_encoders.array[i]);
		}
		da_free(encoder->paired_encoders);
	}
	obs_encoder_set_last_error(encoder, NULL);
	pthread_mutex_unlock(&encoder->init_mutex);
}
