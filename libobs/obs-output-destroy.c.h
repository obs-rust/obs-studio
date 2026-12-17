#include "libobs/build/libobs.pch.h"

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool active(const struct obs_output *output);
static inline bool reconnecting(const struct obs_output *output);
static inline void join_end_data_capture_thread(struct obs_output *output);
static inline void clear_raw_audio_buffers(obs_output_t *output);
static void destroy_caption_track(struct caption_track_data **ctrack_ptr);

/* Defined by obs-output-reconnect-thread-fields.c.h in core-output. */
void obs_output_reconnect_thread_wait_running(obs_output_t *output);

void obs_output_destroy(obs_output_t *output)
{
	if (output) {
		obs_context_data_remove(&output->context);

		blog(LOG_DEBUG, "output '%s' destroyed", output->context.name);

		/* An output waiting to reconnect is not active, but its reconnect
		 * thread still waits on reconnect_stop_event: the stop ends the
		 * wait and joins the thread before anything is freed (#6503). */
		if (output->valid && (active(output) || reconnecting(output)))
			obs_output_actual_stop(output, true, 0);

		/* A stop of this output may still run on another thread (an
		 * encoder error's forced stop, or the stop this destroy's own
		 * forced stop was left pending for): it ends, pending stop
		 * included, before anything is freed (#6678). Its end of
		 * capture can signal the stopping event while it still runs. */
		while (os_atomic_load_long(&output->stop_state))
			os_sleep_ms(1);

		/* A reconnect thread that reconnected is not joined by the stop:
		 * it detached itself and still finishes its start and its tail
		 * against the output (#7015). */
		obs_output_reconnect_thread_wait_running(output);

		os_event_wait(output->stopping_event);
		join_end_data_capture_thread(output);

		if (output->service)
			output->service->output = NULL;
		if (output->context.data)
			output->info.destroy(output->context.data);

		free_packets(output);

		for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
			if (output->video_encoders[i]) {
				obs_encoder_remove_output(output->video_encoders[i], output);
				obs_encoder_release(output->video_encoders[i]);
			}
			if (output->caption_tracks[i]) {
				destroy_caption_track(&output->caption_tracks[i]);
			}
		}

		for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
			if (output->audio_encoders[i]) {
				obs_encoder_remove_output(output->audio_encoders[i], output);
				obs_encoder_release(output->audio_encoders[i]);
			}
		}

		da_free(output->keyframe_group_tracking);

		for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
			da_free(output->encoder_packet_times[i]);

		da_free(output->pkt_callbacks);

		clear_raw_audio_buffers(output);

		os_event_destroy(output->stopping_event);
		pthread_mutex_destroy(&output->pause.mutex);
		pthread_mutex_destroy(&output->interleaved_mutex);
		pthread_mutex_destroy(&output->delay_mutex);
		pthread_mutex_destroy(&output->pkt_callbacks_mutex);
		os_event_destroy(output->reconnect_stop_event);
		obs_context_data_free(&output->context);
		deque_free(&output->delay_data);
		if (output->owns_info_id)
			bfree((void *)(uintptr_t)output->info.id);
		if (output->last_error_message)
			bfree(output->last_error_message);
		bfree(output);
	}
}
