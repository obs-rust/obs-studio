#include "build/libobs-ported-wasapi-output.pch.h"

/* The playback half of the Windows WASAPI audio monitor (#6800), whose
 * lifecycle half is wasapi-output-monitor.c.h: the capture callback that
 * resamples the source's audio and writes it to the device, and the delay
 * decisions it runs. The reference build compiles both halves, and the hybrid
 * replaces both with rust/obs-audio-monitoring/src/wasapi_monitor.rs and
 * wasapi_playback.rs. The two halves call each other only through the
 * declarations of wasapi-output-monitor.h.
 *
 * Every field read and every COM call here is a step of
 * wasapi-output-adapter.c.h, so the playback core of
 * rust/obs-audio-monitoring/src/wasapi_playback.rs replaces this file
 * statement for statement. The locals the C keeps across those steps -- the
 * resampled planes, the frame count, the timestamp offset, the pad and the
 * render buffer -- live in struct wasapi_playback, which the adapter owns. */

/* #define DEBUG_AUDIO */

static bool process_audio_delay(struct wasapi_playback *playback, uint64_t ts, uint32_t pad)
{
	struct audio_monitor *monitor = playback->monitor;
	uint64_t last_frame_ts = *wasapi_playback_last_frame_ts(monitor);
	uint64_t cur_time = wasapi_playback_now_ns();
	uint64_t front_ts;
	uint64_t cur_ts;
	int64_t diff;

	/* cut off audio if long-since leftover audio in delay buffer */
	if (wasapi_playback_stale(monitor, cur_time))
		wasapi_playback_deque_clear(monitor);

	/* Signed offsets intentionally wrap in the unsigned timestamp domain. */
	ts += (uint64_t)wasapi_playback_sync_offset(monitor);

	wasapi_playback_push_packet(playback, ts);

	wasapi_playback_track_video_ts(playback, last_frame_ts);

	while (wasapi_playback_queue_size(monitor) != 0) {
		bool bad_diff;
		enum audio_monitor_delay_verdict verdict;

		cur_ts = wasapi_playback_peek_ts(monitor);
		diff = audio_monitor_delay_diff(cur_ts, wasapi_playback_pad_ns(monitor, pad), last_frame_ts, &front_ts);
		bad_diff = audio_monitor_delay_unsynced(last_frame_ts, diff) ||
			   audio_monitor_delay_stalled(wasapi_playback_time_since_prev(monitor));
		verdict = audio_monitor_delay_judge_diff(bad_diff, diff);

		/* delay audio if rushing */
		if (verdict == AUDIO_MONITOR_DELAY_HOLD) {
#ifdef DEBUG_AUDIO
			blog(LOG_INFO,
			     "audio rushing, cutting audio, "
			     "diff: %lld, delay buffer size: %lu, "
			     "v: %llu: a: %llu",
			     diff, (int)wasapi_playback_queue_size(monitor), last_frame_ts, front_ts);
#endif
			return false;
		}

		wasapi_playback_pop_packet(playback);

		/* cut audio if dragging */
		if (verdict == AUDIO_MONITOR_DELAY_DRAG && wasapi_playback_queue_size(monitor) > 0) {
#ifdef DEBUG_AUDIO
			blog(LOG_INFO,
			     "audio dragging, cutting audio, "
			     "diff: %lld, delay buffer size: %lu, "
			     "v: %llu: a: %llu",
			     diff, (int)wasapi_playback_queue_size(monitor), last_frame_ts, front_ts);
#endif
			continue;
		}

		return true;
	}

	return false;
}

/* Whether it is too early for the next try to open the device (#8000). */
static bool too_early(struct audio_monitor *monitor)
{
	return wasapi_monitor_retry_wait(monitor) != 0 && wasapi_playback_now_ns() < wasapi_monitor_retry_at(monitor);
}

/* One more failure since a packet last played: the next try has to wait. */
static void wait_longer(struct audio_monitor *monitor)
{
	uint64_t wait = wasapi_monitor_retry_wait(monitor);

	if (wait == 0)
		wait = AUDIO_MONITOR_FIRST_WAIT_NS;
	else if (wait > AUDIO_MONITOR_LONGEST_WAIT_NS / 2)
		wait = AUDIO_MONITOR_LONGEST_WAIT_NS;
	else
		wait *= 2;

	wasapi_monitor_set_retry(monitor, wait, wasapi_playback_now_ns() + wait);
}

/* Logs the first loss of the stream, after which the next packet opens it
 * again. The next losses are not news until a packet has played, and have to
 * wait. */
static void stream_lost(struct audio_monitor *monitor, enum wasapi_playback_call call, int32_t hr)
{
	if (wasapi_playback_stream_lost(monitor)) {
		wait_longer(monitor);
		return;
	}

	wasapi_playback_set_stream_lost(monitor, true);
	wasapi_playback_log_stream_lost(monitor, call, hr);
}

void on_audio_playback(void *param, obs_source_t *source, const struct audio_data *audio_data, bool muted)
{
	UNUSED_PARAMETER(muted);

	struct audio_monitor *monitor = param;
	struct wasapi_playback *playback = NULL;
	float vol;
	int32_t hr;

	if (!wasapi_playback_try_lock(monitor)) {
		return;
	}
	if (wasapi_playback_activate_refs(source) == 0) {
		goto unlock;
	}

	while (!wasapi_playback_has_client(monitor)) {
		char *id;
		uint64_t epoch;

		if (wasapi_playback_is_ignored(monitor))
			goto unlock;
		if (too_early(monitor)) {
			goto unlock;
		}
		epoch = wasapi_playback_epoch(monitor);
		wasapi_playback_unlock(monitor);
		id = wasapi_ref_copy_device_id();
		if (!wasapi_playback_try_lock(monitor)) {
			wasapi_ref_free_device_id(id);
			return;
		}
		if (wasapi_playback_has_client(monitor)) {
			wasapi_ref_free_device_id(id);
			break;
		}
		if (wasapi_playback_is_ignored(monitor)) {
			wasapi_ref_free_device_id(id);
			goto unlock;
		}
		if (wasapi_playback_epoch(monitor) != epoch) {
			wasapi_ref_free_device_id(id);
			continue;
		}
		if (!audio_monitor_init_wasapi_with_id(monitor, id)) {
			wasapi_ref_free_device_id(id);
			wasapi_playback_set_stream_lost(monitor, true);
			wait_longer(monitor);
			goto free_for_reconnect;
		}
		wasapi_ref_free_device_id(id);
	}

	playback = wasapi_playback_create(monitor);

	if (!wasapi_playback_resample(playback, audio_data)) {
		goto unlock;
	}

	hr = wasapi_playback_get_current_padding(playback);
	if (FAILED(hr)) {
		stream_lost(monitor, WASAPI_PLAYBACK_GET_CURRENT_PADDING, hr);
		goto free_for_reconnect;
	}

	if (wasapi_playback_source_has_video(monitor) && !wasapi_playback_decoupled(source)) {
		if (!process_audio_delay(playback, wasapi_playback_audio_ts(playback, audio_data),
					 wasapi_playback_pad(playback))) {
			goto unlock;
		}
	}

	hr = wasapi_playback_get_buffer(playback);
	if (FAILED(hr)) {
		stream_lost(monitor, WASAPI_PLAYBACK_GET_BUFFER, hr);
		goto free_for_reconnect;
	}

	/* apply volume */
	vol = wasapi_playback_user_volume(source);
	if (!close_float(vol, 1.0f, EPSILON)) {
		wasapi_playback_apply_volume(playback, vol);
	}
	wasapi_playback_copy_to_output(playback);

	hr = wasapi_playback_release_buffer(playback);
	if (FAILED(hr)) {
		stream_lost(monitor, WASAPI_PLAYBACK_RELEASE_BUFFER, hr);
		goto free_for_reconnect;
	}
	if (wasapi_playback_stream_lost(monitor)) {
		wasapi_playback_set_stream_lost(monitor, false);
		wasapi_monitor_set_retry(monitor, 0, 0);
		wasapi_playback_log_plays_again(monitor);
	}

	goto unlock;

free_for_reconnect:
	audio_monitor_free_for_reconnect(monitor);
unlock:
	wasapi_playback_destroy(playback);
	wasapi_playback_unlock(monitor);
}
