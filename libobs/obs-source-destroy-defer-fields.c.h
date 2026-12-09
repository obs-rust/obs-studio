#include "libobs/build/libobs.pch.h"

/* What obs_source_destroy_defer() reads, stores, frees, logs and calls (the
 * hidden obs-source export of obs_source_destroy_defer(), #6001): each is
 * one field read or store, one free, one destroy, one log line or one
 * call. obs_source_destroy() queues the export on the destruction thread
 * by name (obs-source-destroy-fields.c.h). */

void obs_source_destroy_defer_context_wait(obs_source_t *source);
void obs_source_destroy_defer_context_wait(obs_source_t *source)
{
	obs_context_wait(&source->context);
}

void obs_source_destroy_defer_signal_destroy(obs_source_t *source);
void obs_source_destroy_defer_signal_destroy(obs_source_t *source)
{
	obs_source_dosignal(source, "source_destroy", "destroy");
}

bool obs_source_destroy_defer_has_data(const obs_source_t *source);
bool obs_source_destroy_defer_has_data(const obs_source_t *source)
{
	return source->context.data != NULL;
}

void obs_source_destroy_defer_type_destroy(obs_source_t *source);
void obs_source_destroy_defer_type_destroy(obs_source_t *source)
{
	obs_source_t *gpu_previous = obs_gpu_owner_push(source); /* #6087 */
	source->info.destroy(source->context.data);
	obs_gpu_owner_pop(gpu_previous);
}

void obs_source_destroy_defer_clear_data(obs_source_t *source);
void obs_source_destroy_defer_clear_data(obs_source_t *source)
{
	source->context.data = NULL;
}

void obs_source_destroy_defer_log_destroyed(const obs_source_t *source);
void obs_source_destroy_defer_log_destroyed(const obs_source_t *source)
{
	blog(LOG_DEBUG, "%ssource '%s' destroyed", source->context.private ? "private " : "", source->context.name);
}

void obs_source_destroy_defer_monitor_destroy(obs_source_t *source);
void obs_source_destroy_defer_monitor_destroy(obs_source_t *source)
{
	audio_monitor_destroy(source->monitor);
	if (obs->audio.monitoring_mix && source->monitoring_mix_source)
		monitoring_mix_remove_source(obs->audio.monitoring_mix, source->monitoring_mix_source);
}

void obs_source_destroy_defer_unregister_push_to_talk(obs_source_t *source);
void obs_source_destroy_defer_unregister_push_to_talk(obs_source_t *source)
{
	obs_hotkey_unregister(source->push_to_talk_key);
}

void obs_source_destroy_defer_unregister_push_to_mute(obs_source_t *source);
void obs_source_destroy_defer_unregister_push_to_mute(obs_source_t *source)
{
	obs_hotkey_unregister(source->push_to_mute_key);
}

void obs_source_destroy_defer_unregister_mute_pair(obs_source_t *source);
void obs_source_destroy_defer_unregister_mute_pair(obs_source_t *source)
{
	obs_hotkey_pair_unregister(source->mute_unmute_key);
}

void obs_source_destroy_defer_unregister_monitor_pair(obs_source_t *source);
void obs_source_destroy_defer_unregister_monitor_pair(obs_source_t *source)
{
	obs_hotkey_pair_unregister(source->monitor_on_off_key);
}

size_t obs_source_destroy_defer_async_cache_num(const obs_source_t *source);
size_t obs_source_destroy_defer_async_cache_num(const obs_source_t *source)
{
	return source->async_cache.num;
}

/* obs_source_frame_decref() of obs-source-destroy-defer.c.h, inline. */
void obs_source_destroy_defer_decref_cached_frame(obs_source_t *source, size_t index);
void obs_source_destroy_defer_decref_cached_frame(obs_source_t *source, size_t index)
{
	struct obs_source_frame *frame = source->async_cache.array[index].frame;
	if (os_atomic_dec_long(&frame->refs) == 0)
		obs_source_frame_destroy(frame);
}

void obs_source_destroy_defer_enter_graphics(void);
void obs_source_destroy_defer_enter_graphics(void)
{
	gs_enter_context(obs->video.graphics);
}

bool obs_source_destroy_defer_has_async_texrender(const obs_source_t *source);
bool obs_source_destroy_defer_has_async_texrender(const obs_source_t *source)
{
	return source->async_texrender != NULL;
}

void obs_source_destroy_defer_destroy_async_texrender(obs_source_t *source);
void obs_source_destroy_defer_destroy_async_texrender(obs_source_t *source)
{
	gs_texrender_destroy(source->async_texrender);
}

bool obs_source_destroy_defer_has_async_prev_texrender(const obs_source_t *source);
bool obs_source_destroy_defer_has_async_prev_texrender(const obs_source_t *source)
{
	return source->async_prev_texrender != NULL;
}

void obs_source_destroy_defer_destroy_async_prev_texrender(obs_source_t *source);
void obs_source_destroy_defer_destroy_async_prev_texrender(obs_source_t *source)
{
	gs_texrender_destroy(source->async_prev_texrender);
}

void obs_source_destroy_defer_destroy_async_texture(obs_source_t *source, size_t plane);
void obs_source_destroy_defer_destroy_async_texture(obs_source_t *source, size_t plane)
{
	gs_texture_destroy(source->async_textures[plane]);
}

void obs_source_destroy_defer_destroy_async_prev_texture(obs_source_t *source, size_t plane);
void obs_source_destroy_defer_destroy_async_prev_texture(obs_source_t *source, size_t plane)
{
	gs_texture_destroy(source->async_prev_textures[plane]);
}

bool obs_source_destroy_defer_has_filter_texrender(const obs_source_t *source);
bool obs_source_destroy_defer_has_filter_texrender(const obs_source_t *source)
{
	return source->filter_texrender != NULL;
}

void obs_source_destroy_defer_destroy_filter_texrender(obs_source_t *source);
void obs_source_destroy_defer_destroy_filter_texrender(obs_source_t *source)
{
	gs_texrender_destroy(source->filter_texrender);
}

bool obs_source_destroy_defer_has_color_space_texrender(const obs_source_t *source);
bool obs_source_destroy_defer_has_color_space_texrender(const obs_source_t *source)
{
	return source->color_space_texrender != NULL;
}

void obs_source_destroy_defer_destroy_color_space_texrender(obs_source_t *source);
void obs_source_destroy_defer_destroy_color_space_texrender(obs_source_t *source)
{
	gs_texrender_destroy(source->color_space_texrender);
}

void obs_source_destroy_defer_leave_graphics(void);
void obs_source_destroy_defer_leave_graphics(void)
{
	gs_leave_context();
}

void obs_source_destroy_defer_free_audio_data(obs_source_t *source, size_t plane);
void obs_source_destroy_defer_free_audio_data(obs_source_t *source, size_t plane)
{
	bfree(source->audio_data.data[plane]);
}

void obs_source_destroy_defer_free_audio_input(obs_source_t *source, size_t channel);
void obs_source_destroy_defer_free_audio_input(obs_source_t *source, size_t channel)
{
	deque_free(&source->audio_input_buf[channel]);
}

void obs_source_destroy_defer_destroy_resampler(obs_source_t *source);
void obs_source_destroy_defer_destroy_resampler(obs_source_t *source)
{
	audio_resampler_destroy(source->resampler);
}

void obs_source_destroy_defer_free_audio_output(obs_source_t *source);
void obs_source_destroy_defer_free_audio_output(obs_source_t *source)
{
	bfree(source->audio_output_buf[0][0]);
}

void obs_source_destroy_defer_free_audio_mix(obs_source_t *source);
void obs_source_destroy_defer_free_audio_mix(obs_source_t *source)
{
	bfree(source->audio_mix_buf[0]);
}

void obs_source_destroy_defer_destroy_preload_frame(obs_source_t *source);
void obs_source_destroy_defer_destroy_preload_frame(obs_source_t *source)
{
	obs_source_frame_destroy(source->async_preload_frame);
}

uint32_t obs_source_destroy_defer_info_type(const obs_source_t *source);
uint32_t obs_source_destroy_defer_info_type(const obs_source_t *source)
{
	return (uint32_t)source->info.type;
}

void obs_source_destroy_defer_transition_free(obs_source_t *source);
void obs_source_destroy_defer_transition_free(obs_source_t *source)
{
	obs_transition_free(source);
}

void obs_source_destroy_defer_free_audio_actions(obs_source_t *source);
void obs_source_destroy_defer_free_audio_actions(obs_source_t *source)
{
	da_free(source->audio_actions);
}

void obs_source_destroy_defer_free_audio_cb_list(obs_source_t *source);
void obs_source_destroy_defer_free_audio_cb_list(obs_source_t *source)
{
	da_free(source->audio_cb_list);
}

void obs_source_destroy_defer_free_caption_cb_list(obs_source_t *source);
void obs_source_destroy_defer_free_caption_cb_list(obs_source_t *source)
{
	da_free(source->caption_cb_list);
}

void obs_source_destroy_defer_free_async_cache(obs_source_t *source);
void obs_source_destroy_defer_free_async_cache(obs_source_t *source)
{
	da_free(source->async_cache);
}

void obs_source_destroy_defer_free_async_frames(obs_source_t *source);
void obs_source_destroy_defer_free_async_frames(obs_source_t *source)
{
	da_free(source->async_frames);
}

void obs_source_destroy_defer_free_filters(obs_source_t *source);
void obs_source_destroy_defer_free_filters(obs_source_t *source)
{
	da_free(source->filters);
}

void obs_source_destroy_defer_free_media_actions(obs_source_t *source);
void obs_source_destroy_defer_free_media_actions(obs_source_t *source)
{
	da_free(source->media_actions);
}

void obs_source_destroy_defer_destroy_filter_mutex(obs_source_t *source);
void obs_source_destroy_defer_destroy_filter_mutex(obs_source_t *source)
{
	pthread_mutex_destroy(&source->filter_mutex);
}

void obs_source_destroy_defer_destroy_audio_actions_mutex(obs_source_t *source);
void obs_source_destroy_defer_destroy_audio_actions_mutex(obs_source_t *source)
{
	pthread_mutex_destroy(&source->audio_actions_mutex);
}

void obs_source_destroy_defer_destroy_audio_buf_mutex(obs_source_t *source);
void obs_source_destroy_defer_destroy_audio_buf_mutex(obs_source_t *source)
{
	pthread_mutex_destroy(&source->audio_buf_mutex);
}

void obs_source_destroy_defer_destroy_audio_cb_mutex(obs_source_t *source);
void obs_source_destroy_defer_destroy_audio_cb_mutex(obs_source_t *source)
{
	pthread_mutex_destroy(&source->audio_cb_mutex);
}

void obs_source_destroy_defer_destroy_audio_mutex(obs_source_t *source);
void obs_source_destroy_defer_destroy_audio_mutex(obs_source_t *source)
{
	pthread_mutex_destroy(&source->audio_mutex);
}

void obs_source_destroy_defer_destroy_caption_cb_mutex(obs_source_t *source);
void obs_source_destroy_defer_destroy_caption_cb_mutex(obs_source_t *source)
{
	pthread_mutex_destroy(&source->caption_cb_mutex);
}

void obs_source_destroy_defer_destroy_async_mutex(obs_source_t *source);
void obs_source_destroy_defer_destroy_async_mutex(obs_source_t *source)
{
	pthread_mutex_destroy(&source->async_mutex);
}

void obs_source_destroy_defer_destroy_media_actions_mutex(obs_source_t *source);
void obs_source_destroy_defer_destroy_media_actions_mutex(obs_source_t *source)
{
	pthread_mutex_destroy(&source->media_actions_mutex);
}

void obs_source_destroy_defer_release_private_settings(obs_source_t *source);
void obs_source_destroy_defer_release_private_settings(obs_source_t *source)
{
	obs_data_release(source->private_settings);
}

void obs_source_destroy_defer_context_data_free(obs_source_t *source);
void obs_source_destroy_defer_context_data_free(obs_source_t *source)
{
	obs_context_data_free(&source->context);
}

bool obs_source_destroy_defer_owns_info_id(const obs_source_t *source);
bool obs_source_destroy_defer_owns_info_id(const obs_source_t *source)
{
	return source->owns_info_id;
}

void obs_source_destroy_defer_free_info_id(obs_source_t *source);
void obs_source_destroy_defer_free_info_id(obs_source_t *source)
{
	bfree((void *)(uintptr_t)source->info.id);
}

void obs_source_destroy_defer_free_unversioned_id(obs_source_t *source);
void obs_source_destroy_defer_free_unversioned_id(obs_source_t *source)
{
	bfree((void *)(uintptr_t)source->info.unversioned_id);
}

void obs_source_destroy_defer_free_source(obs_source_t *source);
void obs_source_destroy_defer_free_source(obs_source_t *source)
{
	/* Its GPU resources still alive stay with it as not freed (#6087). */
	source_profiler_gpu_owner_gone(source);
	bfree(source);
}

_Static_assert(MAX_AV_PLANES == 8, "obs-source::source_destroy_defer::MAX_AV_PLANES");
_Static_assert(MAX_AUDIO_CHANNELS == 8, "obs-source::source_destroy_defer::MAX_AUDIO_CHANNELS");
_Static_assert(OBS_SOURCE_TYPE_TRANSITION == 2, "obs-source::source_destroy_defer::OBS_SOURCE_TYPE_TRANSITION");
