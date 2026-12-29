/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs.pch.h"

/* Private adapter, not a new public API (obs-source-audio-output-seam.h). */

/* the shim reads struct audio_data (obs-source-seam, ffi/source_audio_output.rs) */
_Static_assert(MAX_AV_PLANES == 8, "MAX_AV_PLANES");
_Static_assert(offsetof(struct audio_data, data) == 0, "struct audio_data");
_Static_assert(offsetof(struct audio_data, frames) == 8 * sizeof(void *), "struct audio_data");
_Static_assert(offsetof(struct audio_data, timestamp) == 8 * sizeof(void *) + 8, "struct audio_data");
_Static_assert(sizeof(enum obs_monitoring_type) == sizeof(int), "enum obs_monitoring_type is passed as int");

uint64_t obs_source_audio_output_seam_now(void)
{
	return os_gettime_ns();
}

uint32_t obs_source_audio_output_seam_sample_rate(void)
{
	return audio_output_get_sample_rate(obs->audio.audio);
}

size_t obs_source_audio_output_seam_channels(void)
{
	return audio_output_get_channels(obs->audio.audio);
}

uint64_t obs_source_audio_output_seam_get_next_audio_ts_min(const obs_source_t *source)
{
	return source->next_audio_ts_min;
}

void obs_source_audio_output_seam_set_next_audio_ts_min(obs_source_t *source, uint64_t value)
{
	source->next_audio_ts_min = value;
}

int obs_source_audio_output_seam_get_monitoring_type(const obs_source_t *source)
{
	return (int)source->monitoring_type;
}

bool obs_source_audio_output_seam_get_async_unbuffered(const obs_source_t *source)
{
	return source->async_unbuffered;
}

bool obs_source_audio_output_seam_get_async_decoupled(const obs_source_t *source)
{
	return source->async_decoupled;
}

bool obs_source_audio_output_seam_compensating(const obs_source_t *source)
{
	return source->resampler && source->last_async_compensation;
}

void obs_source_audio_output_seam_set_compensation_error(obs_source_t *source, int64_t error)
{
	audio_resampler_set_compensation_error(source->resampler, error);
}

void obs_source_audio_output_seam_log_ts_jump(const obs_source_t *source, uint64_t diff, uint64_t expected,
					      uint64_t timestamp)
{
	blog(LOG_DEBUG,
	     "Timestamp for source '%s' jumped by '%" PRIu64 "', "
	     "expected value %" PRIu64 ", input value %" PRIu64,
	     obs_context_name_load(&source->context), diff, expected, timestamp);
}

void obs_source_audio_output_seam_log_ts_exceeded(const obs_source_t *source, uint64_t diff, uint64_t expected,
						  uint64_t timestamp)
{
	blog(LOG_DEBUG,
	     "Audio timestamp for '%s' exceeded TS_SMOOTHING_THRESHOLD, diff=%" PRIu64 " ns, expected %" PRIu64
	     ", input %" PRIu64,
	     obs_context_name_load(&source->context), diff, expected, timestamp);
}

bool obs_source_audio_output_seam_muted(obs_source_t *source, uint64_t os_time)
{
	return source_muted(source, os_time);
}

void obs_source_audio_output_seam_signal_audio_data(obs_source_t *source, const struct audio_data *data, bool muted)
{
	source_signal_audio_data(source, data, muted);
}
