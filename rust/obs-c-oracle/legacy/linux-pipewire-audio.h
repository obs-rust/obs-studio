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

/* The two process callbacks of the original plugins/linux-pipewire/pipewire-audio.c.h before the
 * port of their buffer sizes (#7694), without the plugin PCH. The wrapper
 * declares the PipeWire and libobs names they use. */

/* Runs directly on PipeWire's RT data thread (PW_STREAM_FLAG_RT_PROCESS):
 * zero locks, zero heap allocations, zero blog(), zero obs_source_output_audio(). */
static void pw_capture_on_process(void *userdata)
{
	struct pw_audio_capture *cap = userdata;
	if (!cap || !cap->stream) {
		return;
	}

	struct pw_buffer *b = pw_stream_dequeue_buffer(cap->stream);
	if (!b) {
		return;
	}

	if (!os_atomic_load_bool(&cap->rt_running)) {
		pw_stream_queue_buffer(cap->stream, b);
		return;
	}

	struct spa_buffer *buf = b->buffer;
	const uint32_t max_ch = (cap->channels > 0 && cap->channels <= MAX_AUDIO_CHANNELS) ? cap->channels
											   : MAX_AUDIO_CHANNELS;
	uint32_t ch = (uint32_t)os_atomic_load_long(&cap->negotiated_channels);
	if (ch > max_ch) {
		ch = max_ch;
	}
	const uint32_t raw_src_ch = (uint32_t)os_atomic_load_long(&cap->negotiated_src_channels);
	const uint32_t src_ch = raw_src_ch >= ch ? raw_src_ch : ch;
	const uint32_t rate = (uint32_t)os_atomic_load_long(&cap->negotiated_rate);
	const bool planar = os_atomic_load_bool(&cap->negotiated_planar);

	if (ch == 0 || ch > MAX_AUDIO_CHANNELS || rate == 0 || !buf || buf->n_datas == 0 || !buf->datas[0].data ||
	    !buf->datas[0].chunk) {
		pw_stream_queue_buffer(cap->stream, b);
		return;
	}

	const uint64_t now = os_gettime_ns();
	uint32_t frames = 0;

	if (planar && buf->n_datas >= ch) {
		frames = buf->datas[0].chunk->size / (uint32_t)sizeof(float);
	} else {
		frames = buf->datas[0].chunk->size / ((uint32_t)sizeof(float) * src_ch);
	}

	if (frames > 0) {
		long min_writable = PW_AUDIO_RING_CAPACITY_FRAMES;
		for (uint32_t i = 0; i < ch; ++i) {
			const long w = spsc_fifo_writable_frames(&cap->rt_rings[i]);
			if (w < min_writable) {
				min_writable = w;
			}
		}

		if ((long)frames > min_writable) {
			os_atomic_inc_long(&cap->rt_overruns);
		} else if (planar && buf->n_datas >= ch) {
			for (uint32_t i = 0; i < ch; ++i) {
				const uint8_t *base = (const uint8_t *)buf->datas[i].data;
				const uint32_t off = buf->datas[i].chunk ? buf->datas[i].chunk->offset : 0u;
				if (base) {
					spsc_fifo_write(&cap->rt_rings[i], (const float *)(base + off), (long)frames);
				}
			}
			__atomic_store_n(&cap->rt_last_timestamp, now, __ATOMIC_RELEASE);
			if (cap->rt_sem) {
				os_sem_post(cap->rt_sem);
			}
		} else {
			const uint8_t *base = (const uint8_t *)buf->datas[0].data;
			const float *interleaved = (const float *)(base + buf->datas[0].chunk->offset);
			float scratch[PW_AUDIO_CHUNK_FRAMES];
			uint32_t offset_frames = 0;
			while (offset_frames < frames) {
				const uint32_t step = (frames - offset_frames) > PW_AUDIO_CHUNK_FRAMES
							      ? PW_AUDIO_CHUNK_FRAMES
							      : (frames - offset_frames);
				for (uint32_t i = 0; i < ch; ++i) {
					for (uint32_t f = 0; f < step; ++f) {
						scratch[f] = interleaved[(size_t)(offset_frames + f) * src_ch + i];
					}
					spsc_fifo_write(&cap->rt_rings[i], scratch, (long)step);
				}
				offset_frames += step;
			}
			__atomic_store_n(&cap->rt_last_timestamp, now, __ATOMIC_RELEASE);
			if (cap->rt_sem) {
				os_sem_post(cap->rt_sem);
			}
		}
	}

	pw_stream_queue_buffer(cap->stream, b);
}

static void pw_output_on_process(void *userdata)
{
	struct pw_audio_output *out = userdata;
	if (!out || !out->stream) {
		return;
	}

	struct pw_buffer *b = pw_stream_dequeue_buffer(out->stream);
	if (!b) {
		return;
	}

	struct spa_buffer *buf = b->buffer;
	if (!buf || buf->n_datas == 0 || !buf->datas[0].data) {
		pw_stream_queue_buffer(out->stream, b);
		return;
	}

	uint32_t frames = out->quantum;
#if PW_CHECK_VERSION(0, 3, 49)
	if (b->requested > 0 && b->requested < (uint64_t)frames) {
		frames = (uint32_t)b->requested;
	}
#endif
	const uint32_t max_frames = buf->datas[0].maxsize / (uint32_t)sizeof(float);
	if (frames > max_frames) {
		frames = max_frames;
	}

	const bool active = os_atomic_load_bool(&out->active);
	const uint32_t ch = out->channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS : out->channels;

	/* Drive monitoring_mix directly on PipeWire's RT hardware clock (#6434). */
	if (active && frames > 0 && out->hw_pull_fn && out->hw_pull_ctx) {
		out->hw_pull_fn(out->hw_pull_ctx, frames);
	}

	if (buf->n_datas >= ch) {
		for (uint32_t i = 0; i < ch; ++i) {
			float *dst = (float *)buf->datas[i].data;
			if (!dst || !buf->datas[i].chunk) {
				continue;
			}
			if (active && frames > 0) {
				spsc_fifo_read(&out->out_rings[i], dst, (long)frames);
			} else if (frames > 0) {
				memset(dst, 0, (size_t)frames * sizeof(float));
			}
			buf->datas[i].chunk->offset = 0;
			buf->datas[i].chunk->stride = (int32_t)sizeof(float);
			buf->datas[i].chunk->size = frames * (uint32_t)sizeof(float);
		}
	}

	pw_stream_queue_buffer(out->stream, b);
}
