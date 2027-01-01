#include "libobs/build/libobs.pch.h"

/* The encoder steps of obs_encoder_shutdown() (#6274). The Rust core runs
 * them in the original's order and decides which run; C keeps the init and
 * mixes mutexes, the plugin's destroy, the packet offset and the divisor
 * counter, the GPU rescale decisions, the mix release and free, the paired
 * encoders' weak releases and the last error, so no layout is mirrored. The
 * pairing and start times have their own owner (obs-encoder-timing-fields.c.h,
 * #7706). Hidden in libobs: not EXPORT. */
void encoder_set_video(obs_encoder_t *encoder, video_t *video);

void obs_encoder_shutdown_entry_lock_init(obs_encoder_t *encoder);
bool obs_encoder_shutdown_entry_has_data(const obs_encoder_t *encoder);
void obs_encoder_shutdown_entry_plugin_destroy(obs_encoder_t *encoder);
void obs_encoder_shutdown_entry_clear_data(obs_encoder_t *encoder);
void obs_encoder_shutdown_entry_reset_timing(obs_encoder_t *encoder);
void obs_encoder_shutdown_entry_lock_mixes(void);
size_t obs_encoder_shutdown_entry_mix_count(void);
int obs_encoder_shutdown_entry_mix_step(const obs_encoder_t *encoder, size_t idx);
void obs_encoder_shutdown_entry_restore_original_video(obs_encoder_t *encoder);
bool obs_encoder_shutdown_entry_release_mix_ref(size_t idx);
void obs_encoder_shutdown_entry_erase_mix(size_t idx);
void obs_encoder_shutdown_entry_unlock_mixes(void);
void obs_encoder_shutdown_entry_release_paired(obs_weak_encoder_t *paired);
void obs_encoder_shutdown_entry_clear_last_error(obs_encoder_t *encoder);
void obs_encoder_shutdown_entry_unlock_init(obs_encoder_t *encoder);

void obs_encoder_shutdown_entry_lock_init(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->init_mutex);
}

bool obs_encoder_shutdown_entry_has_data(const obs_encoder_t *encoder)
{
	return encoder->context.data != NULL;
}

void obs_encoder_shutdown_entry_plugin_destroy(obs_encoder_t *encoder)
{
	encoder->info.destroy(encoder->context.data);
}

void obs_encoder_shutdown_entry_clear_data(obs_encoder_t *encoder)
{
	encoder->context.data = NULL;
}

void obs_encoder_shutdown_entry_reset_timing(obs_encoder_t *encoder)
{
	encoder->offset_usec = 0;
	encoder->frame_rate_divisor_counter = 0;
	os_atomic_set_bool(&encoder->gpu_encode_failed, false);
}

void obs_encoder_shutdown_entry_lock_mixes(void)
{
	pthread_mutex_lock(&obs->video.mixes_mutex);
}

size_t obs_encoder_shutdown_entry_mix_count(void)
{
	return obs->video.mixes.num;
}

int obs_encoder_shutdown_entry_mix_step(const obs_encoder_t *encoder, size_t idx)
{
	struct obs_core_video_mix *mix = obs->video.mixes.array[idx];
	return (int)obs_encoder_gpu_rescale_release_step(mix->video == encoder->media, mix->encoder_only_mix);
}

void obs_encoder_shutdown_entry_restore_original_video(obs_encoder_t *encoder)
{
	encoder_set_video(encoder, encoder->original_video);
}

bool obs_encoder_shutdown_entry_release_mix_ref(size_t idx)
{
	struct obs_core_video_mix *mix = obs->video.mixes.array[idx];
	bool last;
	mix->encoder_refs = obs_encoder_gpu_rescale_release_refs(mix->encoder_refs, &last);
	return last;
}

void obs_encoder_shutdown_entry_erase_mix(size_t idx)
{
	struct obs_core_video_mix *mix = obs->video.mixes.array[idx];
	da_erase(obs->video.mixes, idx);
	obs_free_video_mix(mix);
}

void obs_encoder_shutdown_entry_unlock_mixes(void)
{
	pthread_mutex_unlock(&obs->video.mixes_mutex);
}

void obs_encoder_shutdown_entry_release_paired(obs_weak_encoder_t *paired)
{
	obs_weak_encoder_release(paired);
}

void obs_encoder_shutdown_entry_clear_last_error(obs_encoder_t *encoder)
{
	obs_encoder_set_last_error(encoder, NULL);
}

void obs_encoder_shutdown_entry_unlock_init(obs_encoder_t *encoder)
{
	pthread_mutex_unlock(&encoder->init_mutex);
}
