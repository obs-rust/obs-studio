#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_actual_stop() (#6256). The Rust core runs
 * them in the original's order and decides the route with the stop plan;
 * C keeps the stopping and reconnect events, the unpause, every other atomic
 * and field read and write, the plugin's stop,
 * obs_output_end_data_capture(), the "stop" signal, each caption track's
 * frees under its mutex and the keyframe tracking clear, so no layout is
 * mirrored. The stop guard and the wait for the reconnect thread are the
 * thread owner's (#7705). The C reference's original (libobs.ported-output-actual-stop)
 * reaches the unity-local helpers of obs-output.c.h through these entries.
 * Hidden in libobs: not EXPORT. */

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool active(const struct obs_output *output);
static inline bool reconnecting(const struct obs_output *output);
static inline bool stopping(const struct obs_output *output);
static inline bool delay_active(const struct obs_output *output);
static inline bool delay_capturing(const struct obs_output *output);
static inline bool data_active(struct obs_output *output);
static inline void signal_stop(struct obs_output *output);
static inline void join_end_data_capture_thread(struct obs_output *output);

bool obs_output_actual_stop_entry_stopping(const obs_output_t *output);
void obs_output_actual_stop_entry_unpause(obs_output_t *output);
void obs_output_actual_stop_entry_reset_stopping(obs_output_t *output);
bool obs_output_actual_stop_entry_reconnecting(const obs_output_t *output);
bool obs_output_actual_stop_entry_delay_active(const obs_output_t *output);
void obs_output_actual_stop_entry_signal_reconnect_stop(obs_output_t *output);
bool obs_output_actual_stop_entry_active(const obs_output_t *output);
bool obs_output_actual_stop_entry_data_active(obs_output_t *output);
bool obs_output_actual_stop_entry_delay_capturing(const obs_output_t *output);
bool obs_output_actual_stop_entry_delivered_packet(obs_output_t *output);
bool obs_output_actual_stop_entry_waits_for_video(obs_output_t *output);
uint32_t obs_output_actual_stop_entry_flags(const obs_output_t *output);
bool obs_output_actual_stop_entry_has_data(const obs_output_t *output);
void obs_output_actual_stop_entry_clear_delay_active(obs_output_t *output);
void obs_output_actual_stop_entry_clear_delay_capturing(obs_output_t *output);
void obs_output_actual_stop_entry_set_stop_success(obs_output_t *output);
void obs_output_actual_stop_entry_end_data_capture(obs_output_t *output);
void obs_output_actual_stop_entry_signal_stopping(obs_output_t *output);
void obs_output_actual_stop_entry_plugin_stop(obs_output_t *output, uint64_t ts);
void obs_output_actual_stop_entry_signal_stop(obs_output_t *output);
void obs_output_actual_stop_entry_clear_starting(obs_output_t *output);
bool obs_output_actual_stop_entry_has_caption_track(const obs_output_t *output, size_t idx);
void obs_output_actual_stop_entry_free_captions(obs_output_t *output, size_t idx);
void obs_output_actual_stop_entry_clear_keyframe_tracking(obs_output_t *output);
void obs_output_actual_stop_entry_join_end_data_capture(obs_output_t *output);

bool obs_output_actual_stop_entry_stopping(const obs_output_t *output)
{
	return stopping(output);
}

void obs_output_actual_stop_entry_unpause(obs_output_t *output)
{
	obs_output_pause(output, false);
}

void obs_output_actual_stop_entry_reset_stopping(obs_output_t *output)
{
	os_event_reset(output->stopping_event);
}

bool obs_output_actual_stop_entry_reconnecting(const obs_output_t *output)
{
	return reconnecting(output);
}

bool obs_output_actual_stop_entry_delay_active(const obs_output_t *output)
{
	return delay_active(output);
}

void obs_output_actual_stop_entry_signal_reconnect_stop(obs_output_t *output)
{
	os_event_signal(output->reconnect_stop_event);
}

bool obs_output_actual_stop_entry_active(const obs_output_t *output)
{
	return active(output);
}

bool obs_output_actual_stop_entry_data_active(obs_output_t *output)
{
	return data_active(output);
}

bool obs_output_actual_stop_entry_delay_capturing(const obs_output_t *output)
{
	return delay_capturing(output);
}

bool obs_output_actual_stop_entry_delivered_packet(obs_output_t *output)
{
	return os_atomic_load_bool(&output->delivered_packet);
}

/* An output that got no packet yet: only its video is missing. A video encoder
 * holds back its first packets while it fills its lookahead (#8296). An audio
 * encoder does not, so audio that is missing may never come (#3739).
 * received_audio belongs to the interleaver, under its mutex: the caller is
 * never inside a packet of this output, which would count as delivered. */
bool obs_output_actual_stop_entry_waits_for_video(obs_output_t *output)
{
	bool has_video = false;
	bool has_audio = false;
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		has_video = has_video || output->video_encoders[i];
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		has_audio = has_audio || output->audio_encoders[i];
	if (!has_video || !has_audio)
		return has_video;

	pthread_mutex_lock(&output->interleaved_mutex);
	const bool received_audio = output->received_audio;
	pthread_mutex_unlock(&output->interleaved_mutex);
	return received_audio;
}

uint32_t obs_output_actual_stop_entry_flags(const obs_output_t *output)
{
	return output->info.flags;
}

bool obs_output_actual_stop_entry_has_data(const obs_output_t *output)
{
	return output->context.data != NULL;
}

void obs_output_actual_stop_entry_clear_delay_active(obs_output_t *output)
{
	os_atomic_set_bool(&output->delay_active, false);
}

void obs_output_actual_stop_entry_clear_delay_capturing(obs_output_t *output)
{
	os_atomic_set_bool(&output->delay_capturing, false);
}

void obs_output_actual_stop_entry_set_stop_success(obs_output_t *output)
{
	output->stop_code = OBS_OUTPUT_SUCCESS;
}

void obs_output_actual_stop_entry_end_data_capture(obs_output_t *output)
{
	obs_output_end_data_capture(output);
}

void obs_output_actual_stop_entry_signal_stopping(obs_output_t *output)
{
	os_event_signal(output->stopping_event);
}

void obs_output_actual_stop_entry_plugin_stop(obs_output_t *output, uint64_t ts)
{
	output->info.stop(output->context.data, ts);
}

void obs_output_actual_stop_entry_signal_stop(obs_output_t *output)
{
	signal_stop(output);
}

void obs_output_actual_stop_entry_clear_starting(obs_output_t *output)
{
	os_atomic_set_bool(&output->starting, false);
}

bool obs_output_actual_stop_entry_has_caption_track(const obs_output_t *output, size_t idx)
{
	return output->caption_tracks[idx] != NULL;
}

void obs_output_actual_stop_entry_free_captions(obs_output_t *output, size_t idx)
{
	struct caption_track_data *ctrack = output->caption_tracks[idx];
	pthread_mutex_lock(&ctrack->caption_mutex);
	while (ctrack->caption_head) {
		ctrack->caption_tail = ctrack->caption_head->next;
		bfree(ctrack->caption_head);
		ctrack->caption_head = ctrack->caption_tail;
	}
	pthread_mutex_unlock(&ctrack->caption_mutex);
}

void obs_output_actual_stop_entry_clear_keyframe_tracking(obs_output_t *output)
{
	da_clear(output->keyframe_group_tracking);
}

/* obs_output_shutdown_stop() (#7577): the end-capture thread of a stop
 * before it, joined under its stop_state. */
void obs_output_actual_stop_entry_join_end_data_capture(obs_output_t *output)
{
	join_end_data_capture_thread(output);
}
