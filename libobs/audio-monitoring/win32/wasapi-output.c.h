#include "build/libobs-ported-wasapi-output.pch.h"

/* The playback half of audio-monitoring/win32/wasapi-output.c.h (#6800): the
 * capture callback that resamples the source's audio and writes it to the
 * device, and the delay decisions it runs. The monitor's lifecycle moved to
 * wasapi-output-monitor.c.h, which the C reference builds and
 * rust/obs-audio-monitoring/src/wasapi_monitor.rs replaces; the two halves
 * call each other only through the declarations of wasapi-output-monitor.h.
 * Everything here stays C. */

/* #define DEBUG_AUDIO */

static bool process_audio_delay(struct audio_monitor *monitor, float **data, uint32_t *frames, uint64_t ts,
				uint32_t pad)
{
	obs_source_t *s = monitor->source;
	uint64_t last_frame_ts = s->last_frame_ts;
	uint64_t cur_time = os_gettime_ns();
	uint64_t front_ts;
	uint64_t cur_ts;
	int64_t diff;
	uint32_t blocksize = monitor->channels * sizeof(float);

	/* cut off audio if long-since leftover audio in delay buffer */
	if (audio_monitor_delay_stale(&monitor->last_recv_time, cur_time))
		deque_free(&monitor->delay_buffer);

	/* Signed offsets intentionally wrap in the unsigned timestamp domain. */
	ts += (uint64_t)obs_source_get_sync_offset(monitor->source);

	deque_push_back(&monitor->delay_buffer, &ts, sizeof(ts));
	deque_push_back(&monitor->delay_buffer, frames, sizeof(*frames));
	deque_push_back(&monitor->delay_buffer, *data, *frames * blocksize);

	audio_monitor_track_video_ts(&monitor->prev_video_ts, &monitor->time_since_prev, last_frame_ts,
				     util_mul_div64(*frames, 1000000000ULL, monitor->sample_rate));

	while (monitor->delay_buffer.size != 0) {
		size_t size;
		bool bad_diff;
		enum audio_monitor_delay_verdict verdict;

		deque_peek_front(&monitor->delay_buffer, &cur_ts, sizeof(ts));
		diff = audio_monitor_delay_diff(cur_ts, util_mul_div64(pad, 1000000000ULL, monitor->sample_rate),
						last_frame_ts, &front_ts);
		bad_diff = audio_monitor_delay_unsynced(last_frame_ts, diff) ||
			   audio_monitor_delay_stalled(monitor->time_since_prev);
		verdict = audio_monitor_delay_judge_diff(bad_diff, diff);

		/* delay audio if rushing */
		if (verdict == AUDIO_MONITOR_DELAY_HOLD) {
#ifdef DEBUG_AUDIO
			blog(LOG_INFO,
			     "audio rushing, cutting audio, "
			     "diff: %lld, delay buffer size: %lu, "
			     "v: %llu: a: %llu",
			     diff, (int)monitor->delay_buffer.size, last_frame_ts, front_ts);
#endif
			return false;
		}

		deque_pop_front(&monitor->delay_buffer, NULL, sizeof(ts));
		deque_pop_front(&monitor->delay_buffer, frames, sizeof(*frames));

		size = *frames * blocksize;
		da_resize(monitor->buf, size);
		deque_pop_front(&monitor->delay_buffer, monitor->buf.array, size);

		/* cut audio if dragging */
		if (verdict == AUDIO_MONITOR_DELAY_DRAG && monitor->delay_buffer.size > 0) {
#ifdef DEBUG_AUDIO
			blog(LOG_INFO,
			     "audio dragging, cutting audio, "
			     "diff: %lld, delay buffer size: %lu, "
			     "v: %llu: a: %llu",
			     diff, (int)monitor->delay_buffer.size, last_frame_ts, front_ts);
#endif
			continue;
		}

		*data = monitor->buf.array;
		return true;
	}

	return false;
}

void on_audio_playback(void *param, obs_source_t *source, const struct audio_data *audio_data, bool muted)
{
	UNUSED_PARAMETER(muted);

	struct audio_monitor *monitor = param;
	uint8_t *resample_data[MAX_AV_PLANES];
	float vol = source->user_volume;
	uint32_t resample_frames;
	uint64_t ts_offset;
	bool success;
	BYTE *output;

	if (!TryAcquireSRWLockExclusive(&monitor->playback_mutex)) {
		return;
	}
	if (os_atomic_load_long(&source->activate_refs) == 0) {
		goto unlock;
	}

	if (!monitor->client && !audio_monitor_init_wasapi(monitor)) {
		goto free_for_reconnect;
	}

	success = audio_resampler_resample(monitor->resampler, resample_data, &resample_frames, &ts_offset,
					   (const uint8_t *const *)audio_data->data, (uint32_t)audio_data->frames);
	if (!success) {
		goto unlock;
	}

	UINT32 pad = 0;
	HRESULT hr = monitor->client->lpVtbl->GetCurrentPadding(monitor->client, &pad);
	if (FAILED(hr)) {
		goto free_for_reconnect;
	}

	bool decouple_audio = source->async_unbuffered && source->async_decoupled;

	if (monitor->source_has_video && !decouple_audio) {
		uint64_t ts = audio_data->timestamp - ts_offset;

		if (!process_audio_delay(monitor, (float **)(&resample_data[0]), &resample_frames, ts, pad)) {
			goto unlock;
		}
	}

	IAudioRenderClient *const render = monitor->render;
	hr = render->lpVtbl->GetBuffer(render, resample_frames, &output);
	if (FAILED(hr)) {
		goto free_for_reconnect;
	}

	/* apply volume */
	if (!close_float(vol, 1.0f, EPSILON)) {
		register float *cur = (float *)resample_data[0];
		register float *end = cur + resample_frames * monitor->channels;

		while (cur < end)
			*(cur++) *= vol;
	}
	memcpy(output, resample_data[0], resample_frames * monitor->channels * sizeof(float));

	hr = render->lpVtbl->ReleaseBuffer(render, resample_frames, 0);
	if (FAILED(hr)) {
		goto free_for_reconnect;
	}

	goto unlock;

free_for_reconnect:
	audio_monitor_free_for_reconnect(monitor);
unlock:
	ReleaseSRWLockExclusive(&monitor->playback_mutex);
}
