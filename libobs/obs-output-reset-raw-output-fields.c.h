#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust reset_raw_output() (#6774), what a raw
 * output's first start resets: the raw audio buffers, the mix's and the
 * set conversion's audio info, get_audio_planes() and get_audio_size(),
 * the audio fields, the start timestamps and pause_reset(). Rust decides
 * which run, in which order, and fills the info. Hidden in libobs: not
 * EXPORT.
 *
 * reset_raw_output() is static in obs-output.c.h's unity group, where
 * obs-output-begin-data-capture-fields.c.h calls it: the forwarder below
 * keeps that name (and the static declaration there), on the hybrid's Rust
 * body or the C reference's original
 * (libobs.ported-output-reset-raw-output). */

static inline void clear_raw_audio_buffers(obs_output_t *output);

void obs_output_reset_raw_output(obs_output_t *output);

static inline void reset_raw_output(obs_output_t *output)
{
	obs_output_reset_raw_output(output);
}

void obs_output_reset_raw_output_clear_buffers(obs_output_t *output);
void obs_output_reset_raw_output_clear_buffers(obs_output_t *output)
{
	clear_raw_audio_buffers(output);
}

bool obs_output_reset_raw_output_has_audio(const obs_output_t *output);
bool obs_output_reset_raw_output_has_audio(const obs_output_t *output)
{
	return output->audio != NULL;
}

void obs_output_reset_raw_output_mix_info(const obs_output_t *output, uint32_t *samples_per_sec, int *format,
					  int *speakers);
void obs_output_reset_raw_output_mix_info(const obs_output_t *output, uint32_t *samples_per_sec, int *format,
					  int *speakers)
{
	const struct audio_output_info *aoi = audio_output_get_info(output->audio);
	*samples_per_sec = aoi->samples_per_sec;
	*format = (int)aoi->format;
	*speakers = (int)aoi->speakers;
}

bool obs_output_reset_raw_output_conversion_set(const obs_output_t *output);
bool obs_output_reset_raw_output_conversion_set(const obs_output_t *output)
{
	return output->audio_conversion_set;
}

void obs_output_reset_raw_output_conversion(const obs_output_t *output, uint32_t *samples_per_sec, int *format,
					    int *speakers);
void obs_output_reset_raw_output_conversion(const obs_output_t *output, uint32_t *samples_per_sec, int *format,
					    int *speakers)
{
	*samples_per_sec = output->audio_conversion.samples_per_sec;
	*format = (int)output->audio_conversion.format;
	*speakers = (int)output->audio_conversion.speakers;
}

size_t obs_output_reset_raw_output_audio_planes(int format, int speakers);
size_t obs_output_reset_raw_output_audio_planes(int format, int speakers)
{
	return get_audio_planes((enum audio_format)format, (enum speaker_layout)speakers);
}

size_t obs_output_reset_raw_output_audio_frame_size(int format, int speakers);
size_t obs_output_reset_raw_output_audio_frame_size(int format, int speakers)
{
	return get_audio_size((enum audio_format)format, (enum speaker_layout)speakers, 1);
}

void obs_output_reset_raw_output_set_sample_rate(obs_output_t *output, uint32_t samples_per_sec);
void obs_output_reset_raw_output_set_sample_rate(obs_output_t *output, uint32_t samples_per_sec)
{
	output->sample_rate = samples_per_sec;
}

void obs_output_reset_raw_output_set_planes(obs_output_t *output, size_t planes);
void obs_output_reset_raw_output_set_planes(obs_output_t *output, size_t planes)
{
	output->planes = planes;
}

void obs_output_reset_raw_output_clear_total_audio_frames(obs_output_t *output);
void obs_output_reset_raw_output_clear_total_audio_frames(obs_output_t *output)
{
	output->total_audio_frames = 0;
}

void obs_output_reset_raw_output_set_audio_size(obs_output_t *output, size_t audio_size);
void obs_output_reset_raw_output_set_audio_size(obs_output_t *output, size_t audio_size)
{
	output->audio_size = audio_size;
}

void obs_output_reset_raw_output_clear_start_timestamps(obs_output_t *output);
void obs_output_reset_raw_output_clear_start_timestamps(obs_output_t *output)
{
	output->audio_start_ts = 0;
	output->video_start_ts = 0;
}

void obs_output_reset_raw_output_pause_reset(obs_output_t *output);
void obs_output_reset_raw_output_pause_reset(obs_output_t *output)
{
	pause_reset(&output->pause);
}
