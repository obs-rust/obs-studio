#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust pause_reset(), video_pause_check() and
 * audio_pause_check() (rust/obs-output, encoder_pause_check): the pause
 * record's mutex and its four times, and an audio buffer's frames, timestamp
 * and planes. Rust decides when each is used (every read and write between
 * one lock and one unlock) and never sees struct pause_data, struct
 * audio_data or the pthread mutex. Neither pointer is ever NULL here, as in
 * the originals. */
void obs_encoder_pause_check_lock(struct pause_data *pause);
void obs_encoder_pause_check_lock(struct pause_data *pause)
{
	pthread_mutex_lock(&pause->mutex);
}

void obs_encoder_pause_check_unlock(struct pause_data *pause);
void obs_encoder_pause_check_unlock(struct pause_data *pause)
{
	pthread_mutex_unlock(&pause->mutex);
}

void obs_encoder_pause_check_set_last_video_ts(struct pause_data *pause, uint64_t ts);
void obs_encoder_pause_check_set_last_video_ts(struct pause_data *pause, uint64_t ts)
{
	pause->last_video_ts = ts;
}

uint64_t obs_encoder_pause_check_ts_start(const struct pause_data *pause);
uint64_t obs_encoder_pause_check_ts_start(const struct pause_data *pause)
{
	return pause->ts_start;
}

void obs_encoder_pause_check_set_ts_start(struct pause_data *pause, uint64_t ts);
void obs_encoder_pause_check_set_ts_start(struct pause_data *pause, uint64_t ts)
{
	pause->ts_start = ts;
}

uint64_t obs_encoder_pause_check_ts_end(const struct pause_data *pause);
uint64_t obs_encoder_pause_check_ts_end(const struct pause_data *pause)
{
	return pause->ts_end;
}

void obs_encoder_pause_check_set_ts_end(struct pause_data *pause, uint64_t ts);
void obs_encoder_pause_check_set_ts_end(struct pause_data *pause, uint64_t ts)
{
	pause->ts_end = ts;
}

uint64_t obs_encoder_pause_check_ts_offset(const struct pause_data *pause);
uint64_t obs_encoder_pause_check_ts_offset(const struct pause_data *pause)
{
	return pause->ts_offset;
}

void obs_encoder_pause_check_set_ts_offset(struct pause_data *pause, uint64_t ts);
void obs_encoder_pause_check_set_ts_offset(struct pause_data *pause, uint64_t ts)
{
	pause->ts_offset = ts;
}

uint32_t obs_encoder_pause_check_frames(const struct audio_data *data);
uint32_t obs_encoder_pause_check_frames(const struct audio_data *data)
{
	return data->frames;
}

void obs_encoder_pause_check_set_frames(struct audio_data *data, uint32_t frames);
void obs_encoder_pause_check_set_frames(struct audio_data *data, uint32_t frames)
{
	data->frames = frames;
}

uint64_t obs_encoder_pause_check_timestamp(const struct audio_data *data);
uint64_t obs_encoder_pause_check_timestamp(const struct audio_data *data)
{
	return data->timestamp;
}

void obs_encoder_pause_check_set_timestamp(struct audio_data *data, uint64_t ts);
void obs_encoder_pause_check_set_timestamp(struct audio_data *data, uint64_t ts)
{
	data->timestamp = ts;
}

/* Whether plane `plane` (below MAX_AV_PLANES) is not NULL. */
bool obs_encoder_pause_check_has_plane(const struct audio_data *data, size_t plane);
bool obs_encoder_pause_check_has_plane(const struct audio_data *data, size_t plane)
{
	return data->data[plane] != NULL;
}

/* Plane `plane` (below MAX_AV_PLANES, not NULL) moves `bytes` on, as
 * unpause_audio() advanced it. */
void obs_encoder_pause_check_advance_plane(struct audio_data *data, size_t plane, uint64_t bytes);
void obs_encoder_pause_check_advance_plane(struct audio_data *data, size_t plane, uint64_t bytes)
{
	data->data[plane] += bytes;
}
