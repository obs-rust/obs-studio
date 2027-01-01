/* pipewire-audio.c.h
 *
 * Copyright (C) 2026 by the obs-rust contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 2 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <http://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: GPL-2.0-or-later
 */

/* The consumer thread of the original plugins/linux-pipewire/pipewire-audio.c.h
 * before the port of its timestamps, channels and speaker layouts (#7694),
 * with the helpers it calls and pw_audio_clamp_quantum, without the plugin
 * PCH. The wrapper declares the PipeWire and libobs names they use. */

static enum speaker_layout pw_audio_channels_to_speakers(uint32_t channels)
{
	switch (channels) {
	case 1:
		return SPEAKERS_MONO;
	case 2:
		return SPEAKERS_STEREO;
	case 3:
		return SPEAKERS_2POINT1;
	case 4:
		return SPEAKERS_4POINT0;
	case 5:
		return SPEAKERS_4POINT1;
	case 6:
		return SPEAKERS_5POINT1;
	case 8:
		return SPEAKERS_7POINT1;
	default:
		return SPEAKERS_UNKNOWN;
	}
}

static uint32_t pw_audio_clamp_quantum(int64_t raw)
{
	switch (raw) {
	case 32:
	case 64:
	case 128:
	case 256:
	case 512:
	case 1024:
		return (uint32_t)raw;
	default:
		return PW_AUDIO_DEFAULT_QUANTUM;
	}
}

static uint64_t pw_audio_chunk_timestamp_ns(uint64_t end_ts, uint64_t remaining_frames, uint32_t sample_rate)
{
	if (sample_rate == 0) {
		return end_ts;
	}
	const uint64_t remaining_ns = util_mul_div64(remaining_frames, 1000000000ULL, (uint64_t)sample_rate);
	return end_ts >= remaining_ns ? end_ts - remaining_ns : 0ULL;
}

static void *pw_capture_consumer_thread(void *arg)
{
	struct pw_audio_capture *cap = arg;
	float planes[MAX_AUDIO_CHANNELS][PW_AUDIO_CHUNK_FRAMES];
	uint64_t prev_anchor_end_ts = 0;
	uint64_t last_chunk_ts = 0;
	uint64_t next_expected_ts = 0;
	bool has_emitted = false;

	os_set_thread_name("linux-pipewire: audio consumer");

	while (os_atomic_load_bool(&cap->rt_running)) {
		if (cap->rt_sem) {
			os_sem_wait(cap->rt_sem);
		}
		if (!os_atomic_load_bool(&cap->rt_running)) {
			break;
		}

		const uint32_t max_ch = (cap->channels > 0 && cap->channels <= MAX_AUDIO_CHANNELS) ? cap->channels
												   : MAX_AUDIO_CHANNELS;
		uint32_t ch = (uint32_t)os_atomic_load_long(&cap->negotiated_channels);
		if (ch > max_ch) {
			ch = max_ch;
		}
		const uint32_t rate = (uint32_t)os_atomic_load_long(&cap->negotiated_rate);
		if (ch == 0 || ch > MAX_AUDIO_CHANNELS || rate == 0) {
			continue;
		}

		for (;;) {
			uint64_t end_ts = 0;
			long batch_avail = 0;
			for (int attempt = 0; attempt < 4; ++attempt) {
				end_ts = __atomic_load_n(&cap->rt_last_timestamp, __ATOMIC_ACQUIRE);
				long avail = LONG_MAX;
				for (uint32_t i = 0; i < ch; ++i) {
					const long r = spsc_fifo_readable_frames(&cap->rt_rings[i]);
					if (r < avail) {
						avail = r;
					}
				}
				batch_avail = avail == LONG_MAX ? 0 : avail;
				if (batch_avail <= 0) {
					break;
				}
				if (__atomic_load_n(&cap->rt_last_timestamp, __ATOMIC_ACQUIRE) == end_ts) {
					break;
				}
			}
			if (batch_avail <= 0) {
				break;
			}

			const bool stale_anchor = has_emitted && end_ts == prev_anchor_end_ts;
			long remaining = batch_avail;
			while (remaining > 0) {
				const long chunk_frames = remaining > PW_AUDIO_CHUNK_FRAMES ? PW_AUDIO_CHUNK_FRAMES
											    : remaining;
				uint64_t chunk_ts =
					stale_anchor ? next_expected_ts
						     : pw_audio_chunk_timestamp_ns(end_ts, (uint64_t)remaining, rate);
				if (has_emitted && chunk_ts <= last_chunk_ts) {
					chunk_ts = next_expected_ts;
				}

				struct obs_source_audio out;
				memset(&out, 0, sizeof(out));
				out.speakers = pw_audio_channels_to_speakers(ch);
				out.samples_per_sec = rate;
				out.format = AUDIO_FORMAT_FLOAT_PLANAR;
				out.frames = (uint32_t)chunk_frames;
				out.timestamp = chunk_ts;

				for (uint32_t i = 0; i < ch; ++i) {
					spsc_fifo_read(&cap->rt_rings[i], planes[i], chunk_frames);
					out.data[i] = (uint8_t *)planes[i];
				}

				obs_source_output_audio(cap->source, &out);

				last_chunk_ts = chunk_ts;
				next_expected_ts = chunk_ts + util_mul_div64((uint64_t)chunk_frames, 1000000000ULL,
									     (uint64_t)rate);
				has_emitted = true;
				remaining -= chunk_frames;
			}
			prev_anchor_end_ts = end_ts;
		}

		const long overruns = os_atomic_load_long(&cap->rt_overruns);
		if (overruns > 0) {
			os_atomic_set_long(&cap->rt_overruns, 0);
			blog(LOG_WARNING, "[pipewire-audio] capture ring overrun (%ldx)", overruns);
		}
	}
	return NULL;
}
