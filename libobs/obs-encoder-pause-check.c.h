#include "libobs/build/libobs.pch.h"

/* The pause checks of an encoder and of a raw output: each takes the pause
 * record's mutex, asks the decisions of obs-encoder-pause.h and writes the
 * record and the buffer back. Hidden (obs-internal.h, no EXPORT). */

void pause_reset(struct pause_data *pause)
{
	pthread_mutex_lock(&pause->mutex);
	pause->last_video_ts = 0;
	pause->ts_start = 0;
	pause->ts_end = 0;
	pause->ts_offset = 0;
	pthread_mutex_unlock(&pause->mutex);
}

static inline bool video_pause_check_internal(struct pause_data *pause, uint64_t ts)
{
	pause->last_video_ts = ts;
	if (obs_encoder_pause_off(pause->ts_start)) {
		return false;
	}

	if (obs_encoder_pause_video_end(pause->ts_end, ts)) {
		pause->ts_start = 0;
		pause->ts_end = 0;

	} else if (obs_encoder_pause_video_drop(pause->ts_start, ts)) {
		return true;
	}

	return false;
}

bool video_pause_check(struct pause_data *pause, uint64_t timestamp)
{
	bool ignore_frame;

	pthread_mutex_lock(&pause->mutex);
	ignore_frame = video_pause_check_internal(pause, timestamp);
	pthread_mutex_unlock(&pause->mutex);

	return ignore_frame;
}

static void pause_audio(struct pause_data *pause, struct audio_data *data, size_t sample_rate)
{
	uint64_t cutoff_frames = obs_encoder_pause_audio_cut_ns(pause->ts_start, data->timestamp);
	cutoff_frames = ns_to_audio_frames(sample_rate, cutoff_frames);

	data->frames = obs_encoder_pause_audio_kept(cutoff_frames);
}

static void unpause_audio(struct pause_data *pause, struct audio_data *data, size_t sample_rate, size_t sample_bytes)
{
	uint64_t cutoff_frames = obs_encoder_pause_audio_cut_ns(pause->ts_end, data->timestamp);
	cutoff_frames = ns_to_audio_frames(sample_rate, cutoff_frames);

	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		if (!data->data[i])
			break;
		data->data[i] += cutoff_frames * sample_bytes;
	}

	data->timestamp = pause->ts_start;
	data->frames = obs_encoder_pause_audio_left(data->frames, cutoff_frames);
	pause->ts_start = 0;
	pause->ts_end = 0;
}

static inline bool audio_pause_check_internal(struct pause_data *pause, struct audio_data *data, size_t sample_rate,
					      size_t sample_bytes)
{
	uint64_t end_ts;

	if (obs_encoder_pause_off(pause->ts_start)) {
		return false;
	}

	end_ts = obs_encoder_pause_audio_end(data->timestamp, audio_frames_to_ns(sample_rate, data->frames));

	int start = obs_encoder_pause_audio_start(pause->ts_start, data->timestamp, end_ts);
	if (start == OBS_ENCODER_PAUSE_AUDIO_START_INSIDE) {
		pause_audio(pause, data, sample_rate);
		return obs_encoder_pause_audio_drop(data->frames);

	} else if (start == OBS_ENCODER_PAUSE_AUDIO_START_BEFORE) {
		int paused = obs_encoder_pause_audio_paused(pause->ts_end, data->timestamp, end_ts);
		if (paused == OBS_ENCODER_PAUSE_AUDIO_PAUSED_UNPAUSE) {
			unpause_audio(pause, data, sample_rate, sample_bytes);
			return obs_encoder_pause_audio_drop(data->frames);

		} else if (paused == OBS_ENCODER_PAUSE_AUDIO_PAUSED_RESUME) {
			pause->ts_start = 0;
			pause->ts_end = 0;
			return obs_encoder_pause_audio_drop(data->frames);
		}

		return true;
	}

	return false;
}

bool audio_pause_check(struct pause_data *pause, struct audio_data *data, size_t sample_rate, size_t sample_bytes)
{
	bool ignore_audio;

	pthread_mutex_lock(&pause->mutex);
	ignore_audio = audio_pause_check_internal(pause, data, sample_rate, sample_bytes);
	data->timestamp -= pause->ts_offset;
	pthread_mutex_unlock(&pause->mutex);

	return ignore_audio;
}
