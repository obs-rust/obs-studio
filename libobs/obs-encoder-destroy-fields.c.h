#include "libobs/build/libobs.pch.h"

/* The encoder steps of obs_encoder_destroy() (#6271). The Rust core runs
 * them in the original's order and decides which run; C keeps the outputs
 * mutex, each output's removal, the "destroyed" line, the group, the audio
 * buffers, the plugin's destroy and every free, so no layout is mirrored.
 * The C reference's original (libobs.ported-encoder-destroy) reaches the
 * unity-local free_audio_buffers() of obs-encoder-audio-buffers-fields.c.h
 * through these entries. Hidden in libobs: not EXPORT. */

void obs_encoder_destroy_entry_lock_outputs(obs_encoder_t *encoder);
size_t obs_encoder_destroy_entry_output_count(const obs_encoder_t *encoder);
void obs_encoder_destroy_entry_remove_from_output(obs_encoder_t *encoder, size_t idx);
void obs_encoder_destroy_entry_free_outputs(obs_encoder_t *encoder);
void obs_encoder_destroy_entry_unlock_outputs(obs_encoder_t *encoder);
void obs_encoder_destroy_entry_log_destroyed(const obs_encoder_t *encoder);
void obs_encoder_destroy_entry_leave_group(obs_encoder_t *encoder);
void obs_encoder_destroy_entry_free_audio_buffers(obs_encoder_t *encoder);
bool obs_encoder_destroy_entry_has_data(const obs_encoder_t *encoder);
void obs_encoder_destroy_entry_plugin_destroy(obs_encoder_t *encoder);
void obs_encoder_destroy_entry_free_callbacks(obs_encoder_t *encoder);
void obs_encoder_destroy_entry_free_roi(obs_encoder_t *encoder);
void obs_encoder_destroy_entry_free_packet_times(obs_encoder_t *encoder);
void obs_encoder_destroy_entry_destroy_mutexes(obs_encoder_t *encoder);
void obs_encoder_destroy_entry_free_context(obs_encoder_t *encoder);
bool obs_encoder_destroy_entry_owns_info_id(const obs_encoder_t *encoder);
void obs_encoder_destroy_entry_free_info_id(obs_encoder_t *encoder);
bool obs_encoder_destroy_entry_has_last_error(const obs_encoder_t *encoder);
void obs_encoder_destroy_entry_free_last_error(obs_encoder_t *encoder);
bool obs_encoder_destroy_entry_has_fps_override(const obs_encoder_t *encoder);
void obs_encoder_destroy_entry_free_fps_override(obs_encoder_t *encoder);
void obs_encoder_destroy_entry_free_encoder(obs_encoder_t *encoder);

void obs_encoder_destroy_entry_lock_outputs(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->outputs_mutex);
}

size_t obs_encoder_destroy_entry_output_count(const obs_encoder_t *encoder)
{
	return encoder->outputs.num;
}

void obs_encoder_destroy_entry_remove_from_output(obs_encoder_t *encoder, size_t idx)
{
	struct obs_output *output = encoder->outputs.array[idx];
	// This happens while the output is still "active", so
	// remove without checking active
	obs_output_remove_encoder_internal(output, encoder);
}

void obs_encoder_destroy_entry_free_outputs(obs_encoder_t *encoder)
{
	da_free(encoder->outputs);
}

void obs_encoder_destroy_entry_unlock_outputs(obs_encoder_t *encoder)
{
	pthread_mutex_unlock(&encoder->outputs_mutex);
}

void obs_encoder_destroy_entry_log_destroyed(const obs_encoder_t *encoder)
{
	blog(LOG_DEBUG, "encoder '%s' destroyed", encoder->context.name);
}

void obs_encoder_destroy_entry_leave_group(obs_encoder_t *encoder)
{
	obs_encoder_set_group(encoder, NULL);
}

void obs_encoder_destroy_entry_free_audio_buffers(obs_encoder_t *encoder)
{
	free_audio_buffers(encoder);
}

bool obs_encoder_destroy_entry_has_data(const obs_encoder_t *encoder)
{
	return encoder->context.data != NULL;
}

void obs_encoder_destroy_entry_plugin_destroy(obs_encoder_t *encoder)
{
	encoder->info.destroy(encoder->context.data);
}

void obs_encoder_destroy_entry_free_callbacks(obs_encoder_t *encoder)
{
	da_free(encoder->callbacks);
}

void obs_encoder_destroy_entry_free_roi(obs_encoder_t *encoder)
{
	da_free(encoder->roi);
}

void obs_encoder_destroy_entry_free_packet_times(obs_encoder_t *encoder)
{
	da_free(encoder->encoder_packet_times);
}

void obs_encoder_destroy_entry_destroy_mutexes(obs_encoder_t *encoder)
{
	pthread_mutex_destroy(&encoder->init_mutex);
	pthread_mutex_destroy(&encoder->callbacks_mutex);
	pthread_mutex_destroy(&encoder->outputs_mutex);
	pthread_mutex_destroy(&encoder->pause.mutex);
	pthread_mutex_destroy(&encoder->roi_mutex);
	pthread_mutex_destroy(&encoder->last_error_mutex);
}

void obs_encoder_destroy_entry_free_context(obs_encoder_t *encoder)
{
	obs_context_data_free(&encoder->context);
}

bool obs_encoder_destroy_entry_owns_info_id(const obs_encoder_t *encoder)
{
	return encoder->owns_info_id;
}

void obs_encoder_destroy_entry_free_info_id(obs_encoder_t *encoder)
{
	bfree((void *)(uintptr_t)encoder->info.id);
}

bool obs_encoder_destroy_entry_has_last_error(const obs_encoder_t *encoder)
{
	return encoder->last_error_message != NULL;
}

void obs_encoder_destroy_entry_free_last_error(obs_encoder_t *encoder)
{
	bfree(encoder->last_error_message);
}

bool obs_encoder_destroy_entry_has_fps_override(const obs_encoder_t *encoder)
{
	return encoder->fps_override != NULL;
}

void obs_encoder_destroy_entry_free_fps_override(obs_encoder_t *encoder)
{
	video_output_free_frame_rate_divisor(encoder->fps_override);
}

void obs_encoder_destroy_entry_free_encoder(obs_encoder_t *encoder)
{
	bfree(encoder);
}
