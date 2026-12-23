#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_actual_stop() (#6256). The Rust core runs
 * them in the original's order and decides the route with the stop plan;
 * C keeps the stopping and reconnect events, the unpause, the reconnect
 * thread's join, every atomic and field read and write, the plugin's stop,
 * obs_output_end_data_capture(), the "stop" signal, each caption track's
 * frees under its mutex and the keyframe tracking clear, so no layout is
 * mirrored. The C reference's original (libobs.ported-output-actual-stop)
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

bool obs_output_actual_stop_entry_begin_stop(obs_output_t *output);
void obs_output_actual_stop_entry_take_stop(obs_output_t *output);
bool obs_output_actual_stop_entry_defer_forced_stop(obs_output_t *output);
bool obs_output_actual_stop_entry_end_stop(obs_output_t *output);
bool obs_output_actual_stop_entry_stopping(const obs_output_t *output);
void obs_output_actual_stop_entry_unpause(obs_output_t *output);
void obs_output_actual_stop_entry_reset_stopping(obs_output_t *output);
bool obs_output_actual_stop_entry_reconnecting(const obs_output_t *output);
bool obs_output_actual_stop_entry_delay_active(const obs_output_t *output);
void obs_output_actual_stop_entry_signal_reconnect_stop(obs_output_t *output);
bool obs_output_actual_stop_entry_reconnect_thread_active(const obs_output_t *output);
void obs_output_actual_stop_entry_join_reconnect_thread(obs_output_t *output);
bool obs_output_actual_stop_entry_active(const obs_output_t *output);
bool obs_output_actual_stop_entry_data_active(obs_output_t *output);
bool obs_output_actual_stop_entry_delay_capturing(const obs_output_t *output);
bool obs_output_actual_stop_entry_delivered_packet(obs_output_t *output);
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

/* One stop at a time (#6491): the output's stop_state, the atomics of the
 * original's guard. */
bool obs_output_actual_stop_entry_begin_stop(obs_output_t *output)
{
	return os_atomic_compare_swap_long(&output->stop_state, 0, OBS_OUTPUT_STOP_RUNNING);
}

/* obs_output_shutdown_stop() (#7577): waits for a running stop to end, then
 * takes the state. */
void obs_output_actual_stop_entry_take_stop(obs_output_t *output)
{
	while (!os_atomic_compare_swap_long(&output->stop_state, 0, OBS_OUTPUT_STOP_RUNNING))
		os_sleep_ms(1);
}

bool obs_output_actual_stop_entry_defer_forced_stop(obs_output_t *output)
{
	/* Marked for the running stop; when that stop ended before the mark,
	 * the mark takes the state, and the pending stop runs here. */
	return os_atomic_exchange_long(&output->stop_state, OBS_OUTPUT_STOP_RUNNING | OBS_OUTPUT_STOP_FORCED_PENDING) ==
	       0;
}

/* When this returns false, the exchange that cleared the state was the
 * stop's last access to the output (#7032). */
bool obs_output_actual_stop_entry_end_stop(obs_output_t *output)
{
	long state = os_atomic_load_long(&output->stop_state);
	for (;;) {
		long next = (state & OBS_OUTPUT_STOP_FORCED_PENDING) ? OBS_OUTPUT_STOP_RUNNING : 0;
		if (os_atomic_compare_exchange_long(&output->stop_state, &state, next))
			return next != 0;
	}
}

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

bool obs_output_actual_stop_entry_reconnect_thread_active(const obs_output_t *output)
{
	return os_atomic_load_bool(&output->reconnect_thread_active);
}

void obs_output_actual_stop_entry_join_reconnect_thread(obs_output_t *output)
{
	pthread_join(output->reconnect_thread, NULL);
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
