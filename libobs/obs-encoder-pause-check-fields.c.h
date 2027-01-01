#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust pause_reset(), video_pause_check() and
 * audio_pause_check() (rust/obs-output, encoder_pause_check): an audio
 * buffer's frames, timestamp and planes. Rust decides when each is used. The
 * pause record has its own owner (obs-pause-record-fields.c.h, #7706). The
 * pointer is never NULL here, as in the originals. */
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
