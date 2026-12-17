#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_destroy() (#6265). The Rust core runs them
 * in the original's order and decides which run; C keeps the list removal,
 * the "destroyed" line, the stop, the stopping event's wait, the end-capture
 * thread's join, the service's back pointer, the plugin's destroy, every
 * encoder and caption track call and every free, so no layout is mirrored.
 * The C reference's original (libobs.ported-output-destroy) reaches the
 * unity-local helpers of obs-output.c.h through these entries. Hidden in
 * libobs: not EXPORT. */

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool active(const struct obs_output *output);
static inline bool reconnecting(const struct obs_output *output);
static inline void join_end_data_capture_thread(struct obs_output *output);
static inline void clear_raw_audio_buffers(obs_output_t *output);
static void destroy_caption_track(struct caption_track_data **ctrack_ptr);

void obs_output_destroy_entry_remove_from_list(obs_output_t *output);
void obs_output_destroy_entry_log_destroyed(const obs_output_t *output);
bool obs_output_destroy_entry_valid(const obs_output_t *output);
bool obs_output_destroy_entry_active(const obs_output_t *output);
bool obs_output_destroy_entry_reconnecting(const obs_output_t *output);
void obs_output_destroy_entry_actual_stop(obs_output_t *output, bool force, uint64_t ts);
void obs_output_destroy_entry_wait_stop_done(obs_output_t *output);
void obs_output_destroy_entry_wait_stopping(obs_output_t *output);
void obs_output_destroy_entry_join_end_data_capture(obs_output_t *output);
bool obs_output_destroy_entry_has_service(const obs_output_t *output);
void obs_output_destroy_entry_unlink_service(obs_output_t *output);
bool obs_output_destroy_entry_has_data(const obs_output_t *output);
void obs_output_destroy_entry_plugin_destroy(obs_output_t *output);
void obs_output_destroy_entry_free_packets(obs_output_t *output);
bool obs_output_destroy_entry_has_encoder(const obs_output_t *output, bool audio, size_t idx);
void obs_output_destroy_entry_encoder_remove_output(obs_output_t *output, bool audio, size_t idx);
void obs_output_destroy_entry_encoder_release(obs_output_t *output, bool audio, size_t idx);
bool obs_output_destroy_entry_has_caption_track(const obs_output_t *output, size_t idx);
void obs_output_destroy_entry_destroy_caption_track(obs_output_t *output, size_t idx);
void obs_output_destroy_entry_destroy_track(struct caption_track_data **ctrack_ptr);
void obs_output_destroy_entry_free_keyframe_tracking(obs_output_t *output);
void obs_output_destroy_entry_free_packet_times(obs_output_t *output, size_t idx);
void obs_output_destroy_entry_free_pkt_callbacks(obs_output_t *output);
void obs_output_destroy_entry_clear_raw_audio_buffers(obs_output_t *output);
void obs_output_destroy_entry_destroy_sync(obs_output_t *output);
void obs_output_destroy_entry_free_context(obs_output_t *output);
void obs_output_destroy_entry_free_delay_data(obs_output_t *output);
bool obs_output_destroy_entry_owns_info_id(const obs_output_t *output);
void obs_output_destroy_entry_free_info_id(obs_output_t *output);
bool obs_output_destroy_entry_has_last_error(const obs_output_t *output);
void obs_output_destroy_entry_free_last_error(obs_output_t *output);
void obs_output_destroy_entry_free_output(obs_output_t *output);

/* Defined by obs-output-reconnect-thread-fields.c.h, later in this group. */
void obs_output_reconnect_thread_wait_running(obs_output_t *output);

void obs_output_destroy_entry_remove_from_list(obs_output_t *output)
{
	obs_context_data_remove(&output->context);
}

void obs_output_destroy_entry_log_destroyed(const obs_output_t *output)
{
	blog(LOG_DEBUG, "output '%s' destroyed", output->context.name);
}

bool obs_output_destroy_entry_valid(const obs_output_t *output)
{
	return output->valid;
}

bool obs_output_destroy_entry_active(const obs_output_t *output)
{
	return active(output);
}

bool obs_output_destroy_entry_reconnecting(const obs_output_t *output)
{
	return reconnecting(output);
}

void obs_output_destroy_entry_actual_stop(obs_output_t *output, bool force, uint64_t ts)
{
	obs_output_actual_stop(output, force, ts);
}

/* Also waits for a reconnect thread that reconnected and detached itself:
 * it still runs against the output (#7015). */
void obs_output_destroy_entry_wait_stop_done(obs_output_t *output)
{
	while (os_atomic_load_long(&output->stop_state))
		os_sleep_ms(1);
	obs_output_reconnect_thread_wait_running(output);
}

void obs_output_destroy_entry_wait_stopping(obs_output_t *output)
{
	os_event_wait(output->stopping_event);
}

void obs_output_destroy_entry_join_end_data_capture(obs_output_t *output)
{
	join_end_data_capture_thread(output);
}

bool obs_output_destroy_entry_has_service(const obs_output_t *output)
{
	return output->service != NULL;
}

void obs_output_destroy_entry_unlink_service(obs_output_t *output)
{
	output->service->output = NULL;
}

bool obs_output_destroy_entry_has_data(const obs_output_t *output)
{
	return output->context.data != NULL;
}

void obs_output_destroy_entry_plugin_destroy(obs_output_t *output)
{
	output->info.destroy(output->context.data);
}

void obs_output_destroy_entry_free_packets(obs_output_t *output)
{
	free_packets(output);
}

bool obs_output_destroy_entry_has_encoder(const obs_output_t *output, bool audio, size_t idx)
{
	return (audio ? output->audio_encoders[idx] : output->video_encoders[idx]) != NULL;
}

void obs_output_destroy_entry_encoder_remove_output(obs_output_t *output, bool audio, size_t idx)
{
	obs_encoder_remove_output(audio ? output->audio_encoders[idx] : output->video_encoders[idx], output);
}

void obs_output_destroy_entry_encoder_release(obs_output_t *output, bool audio, size_t idx)
{
	obs_encoder_release(audio ? output->audio_encoders[idx] : output->video_encoders[idx]);
}

bool obs_output_destroy_entry_has_caption_track(const obs_output_t *output, size_t idx)
{
	return output->caption_tracks[idx] != NULL;
}

void obs_output_destroy_entry_destroy_caption_track(obs_output_t *output, size_t idx)
{
	destroy_caption_track(&output->caption_tracks[idx]);
}

void obs_output_destroy_entry_destroy_track(struct caption_track_data **ctrack_ptr)
{
	destroy_caption_track(ctrack_ptr);
}

void obs_output_destroy_entry_free_keyframe_tracking(obs_output_t *output)
{
	da_free(output->keyframe_group_tracking);
}

void obs_output_destroy_entry_free_packet_times(obs_output_t *output, size_t idx)
{
	da_free(output->encoder_packet_times[idx]);
}

void obs_output_destroy_entry_free_pkt_callbacks(obs_output_t *output)
{
	da_free(output->pkt_callbacks);
}

void obs_output_destroy_entry_clear_raw_audio_buffers(obs_output_t *output)
{
	clear_raw_audio_buffers(output);
}

void obs_output_destroy_entry_destroy_sync(obs_output_t *output)
{
	os_event_destroy(output->stopping_event);
	pthread_mutex_destroy(&output->pause.mutex);
	pthread_mutex_destroy(&output->interleaved_mutex);
	pthread_mutex_destroy(&output->delay_mutex);
	pthread_mutex_destroy(&output->pkt_callbacks_mutex);
	os_event_destroy(output->reconnect_stop_event);
}

void obs_output_destroy_entry_free_context(obs_output_t *output)
{
	obs_context_data_free(&output->context);
}

void obs_output_destroy_entry_free_delay_data(obs_output_t *output)
{
	deque_free(&output->delay_data);
}

bool obs_output_destroy_entry_owns_info_id(const obs_output_t *output)
{
	return output->owns_info_id;
}

void obs_output_destroy_entry_free_info_id(obs_output_t *output)
{
	bfree((void *)(uintptr_t)output->info.id);
}

bool obs_output_destroy_entry_has_last_error(const obs_output_t *output)
{
	return output->last_error_message != NULL;
}

void obs_output_destroy_entry_free_last_error(obs_output_t *output)
{
	bfree(output->last_error_message);
}

void obs_output_destroy_entry_free_output(obs_output_t *output)
{
	bfree(output);
}
