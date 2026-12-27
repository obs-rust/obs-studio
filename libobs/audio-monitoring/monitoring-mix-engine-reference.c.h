/******************************************************************************
    Copyright (C) 2026 pkv <pkv@obsproject.com>
    Copyright (C) 2026 by the obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 3 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs-ported-monitoring-mix-engine.pch.h"

/* C reference implementation of the monitoring-mix inner engine shims,
 * compiled only for libobs-c-reference (hybrid libobs links the Rust
 * obs-audio-monitoring shims instead). */

enum {
	mmix_ref_period_frames = 1024,
	mmix_ref_fifo_capacity = 16385,
};

struct mmix_ref_delay_packet {
	uint64_t timestamp;
	uint32_t frames;
};

struct obs_monitoring_mix_source_handle {
	uint32_t sample_rate;
	uint32_t channels;
	bool source_has_video;
	struct spsc_fifo fifo[MAX_AUDIO_CHANNELS];
	uint64_t last_recv_time;
	uint64_t prev_video_ts;
	uint64_t time_since_prev;
	struct deque delay_buffer;
	DARRAY(float) delay_audio;
};

struct obs_monitoring_mix_source_handle *obs_monitoring_mix_source_create(uint32_t sample_rate, uint32_t channels,
									  bool source_has_video)
{
	if (sample_rate == 0 || channels == 0 || channels > MAX_AUDIO_CHANNELS) {
		return NULL;
	}

	struct obs_monitoring_mix_source_handle *h = bzalloc(sizeof(*h));
	if (!h) {
		return NULL;
	}

	h->sample_rate = sample_rate;
	h->channels = channels;
	h->source_has_video = source_has_video;
	deque_init(&h->delay_buffer);
	da_init(h->delay_audio);

	for (uint32_t ch = 0; ch < channels; ch++) {
		if (!spsc_fifo_init(&h->fifo[ch], mmix_ref_fifo_capacity)) {
			for (uint32_t j = 0; j < ch; j++) {
				spsc_fifo_free(&h->fifo[j]);
			}
			da_free(h->delay_audio);
			deque_free(&h->delay_buffer);
			bfree(h);
			return NULL;
		}
	}

	return h;
}

void obs_monitoring_mix_source_destroy(struct obs_monitoring_mix_source_handle *handle)
{
	if (!handle) {
		return;
	}

	for (uint32_t ch = 0; ch < handle->channels; ch++) {
		spsc_fifo_free(&handle->fifo[ch]);
	}
	da_free(handle->delay_audio);
	deque_free(&handle->delay_buffer);
	bfree(handle);
}

static bool mmix_ref_process_delay(struct obs_monitoring_mix_source_handle *h, const float *const *planes,
				   uint32_t frames, uint64_t timestamp, uint64_t now_ns, uint64_t last_frame_ts,
				   int64_t sync_offset, const float **out_planes, uint32_t *out_frames)
{
	if (now_ns - h->last_recv_time > 1000000000ULL) {
		deque_free(&h->delay_buffer);
	}
	h->last_recv_time = now_ns;

	struct mmix_ref_delay_packet pkt = {
		.timestamp = timestamp + (uint64_t)sync_offset,
		.frames = frames,
	};
	deque_push_back(&h->delay_buffer, &pkt, sizeof(pkt));

	const size_t ch_bytes = (size_t)frames * sizeof(float);
	for (uint32_t ch = 0; ch < h->channels; ch++) {
		deque_push_back(&h->delay_buffer, planes[ch], ch_bytes);
	}

	if (!h->prev_video_ts) {
		h->prev_video_ts = last_frame_ts;
	} else if (h->prev_video_ts == last_frame_ts) {
		h->time_since_prev += audio_frames_to_ns(h->sample_rate, frames);
	} else {
		h->prev_video_ts = last_frame_ts;
		h->time_since_prev = 0;
	}

	long readable = spsc_fifo_readable_frames(&h->fifo[0]);
	for (uint32_t ch = 1; ch < h->channels; ch++) {
		const long ch_readable = spsc_fifo_readable_frames(&h->fifo[ch]);
		if (ch_readable < readable) {
			readable = ch_readable;
		}
	}
	const uint64_t pad_ns = audio_frames_to_ns(h->sample_rate, readable > 0 ? (uint64_t)readable : 0);

	while (h->delay_buffer.size != 0) {
		struct mmix_ref_delay_packet front;
		deque_peek_front(&h->delay_buffer, &front, sizeof(front));
		const uint64_t front_ts = front.timestamp - pad_ns;
		const int64_t diff = (int64_t)front_ts - (int64_t)last_frame_ts;
		const bool bad_diff = !last_frame_ts || llabs(diff) > 5000000000LL || h->time_since_prev > 100000000ULL;

		if (!bad_diff && diff > 75000000LL) {
			return false;
		}

		deque_pop_front(&h->delay_buffer, NULL, sizeof(front));
		const size_t total = (size_t)front.frames * h->channels;
		da_resize(h->delay_audio, total);
		deque_pop_front(&h->delay_buffer, h->delay_audio.array, total * sizeof(float));

		if (!bad_diff && diff < -75000000LL && h->delay_buffer.size != 0) {
			continue;
		}

		*out_frames = front.frames;
		for (uint32_t ch = 0; ch < h->channels; ch++) {
			out_planes[ch] = h->delay_audio.array + (size_t)ch * front.frames;
		}
		return true;
	}
	return false;
}

void obs_monitoring_mix_source_push(const struct obs_monitoring_mix_source_handle *handle, const float *const *planes,
				    uint32_t channels, uint32_t frames, uint64_t timestamp, uint64_t now_ns,
				    const uint64_t *last_frame_ts_ptr, int64_t sync_offset, bool decouple_audio)
{
	if (!handle || !planes || channels == 0 || frames == 0) {
		return;
	}
	const uint64_t last_frame_ts = *last_frame_ts_ptr;

	struct obs_monitoring_mix_source_handle *h = (struct obs_monitoring_mix_source_handle *)(uintptr_t)handle;
	const float *delayed_planes[MAX_AUDIO_CHANNELS] = {0};
	const float *const *src_planes = planes;
	uint32_t src_frames = frames;

	if (h->source_has_video && !decouple_audio) {
		if (!mmix_ref_process_delay(h, planes, frames, timestamp, now_ns, last_frame_ts, sync_offset,
					    delayed_planes, &src_frames)) {
			return;
		}
		src_planes = delayed_planes;
	}

	long to_write = (long)src_frames;
	long writable = spsc_fifo_writable_frames(&h->fifo[0]);
	for (uint32_t ch = 1; ch < h->channels; ch++) {
		const long ch_writable = spsc_fifo_writable_frames(&h->fifo[ch]);
		if (ch_writable < writable) {
			writable = ch_writable;
		}
	}
	if (to_write > writable) {
		to_write = writable;
	}
	if (to_write <= 0) {
		return;
	}
	for (int32_t ch = (int32_t)h->channels - 1; ch >= 0; ch--) {
		spsc_fifo_write(&h->fifo[ch], src_planes[ch], to_write);
	}
}

uint32_t obs_monitoring_mix_source_mix(const struct obs_monitoring_mix_source_handle *handle, float *const *mix_planes,
				       uint32_t channels, uint32_t max_frames, float volume)
{
	if (!handle || !mix_planes || channels == 0 || max_frames == 0) {
		return 0;
	}

	struct obs_monitoring_mix_source_handle *h = (struct obs_monitoring_mix_source_handle *)(uintptr_t)handle;
	const uint32_t ch_count = channels < h->channels ? channels : h->channels;
	float source_buffer[mmix_ref_period_frames];
	long frames = spsc_fifo_readable_frames(&h->fifo[0]);
	for (uint32_t ch = 1; ch < ch_count; ch++) {
		const long ch_readable = spsc_fifo_readable_frames(&h->fifo[ch]);
		if (ch_readable < frames) {
			frames = ch_readable;
		}
	}
	if (frames <= 0) {
		return 0;
	}
	if (frames > (long)max_frames) {
		frames = (long)max_frames;
	}
	if (frames > mmix_ref_period_frames) {
		frames = mmix_ref_period_frames;
	}

	for (int32_t ch = (int32_t)ch_count - 1; ch >= 0; ch--) {
		if (!spsc_fifo_read(&h->fifo[ch], source_buffer, frames)) {
			return 0;
		}
		float *dst = mix_planes[ch];
		for (long f = 0; f < frames; f++) {
			dst[f] += source_buffer[f] * volume;
		}
	}
	return (uint32_t)frames;
}

void obs_monitoring_mix_clamp(float *const *mix_planes, uint32_t channels, uint32_t frames)
{
	if (!mix_planes) {
		return;
	}
	for (uint32_t ch = 0; ch < channels; ch++) {
		float *samples = mix_planes[ch];
		for (uint32_t f = 0; f < frames; f++) {
			float sample = samples[f];
			if (isnan(sample)) {
				sample = 0.0f;
			}
			sample = (sample > 1.0f) ? 1.0f : sample;
			sample = (sample < -1.0f) ? -1.0f : sample;
			samples[f] = sample;
		}
	}
}

bool obs_monitoring_mix_is_valid_period(uint32_t frames)
{
	return frames >= 16 && frames <= 1024 && (frames & (frames - 1)) == 0;
}

bool obs_monitoring_mix_source_is_mirrored(const struct obs_monitoring_mix_source_handle *handle)
{
	UNUSED_PARAMETER(handle);
	return false;
}

struct obs_monitoring_mix_ring_handle {
	struct spsc_fifo fifo;
};

struct obs_monitoring_mix_ring_handle *obs_monitoring_mix_ring_create(uint32_t capacity_frames)
{
	if (capacity_frames < 2) {
		return NULL;
	}
	struct obs_monitoring_mix_ring_handle *h = bzalloc(sizeof(*h));
	if (!h) {
		return NULL;
	}
	if (!spsc_fifo_init(&h->fifo, (long)capacity_frames + 1)) {
		bfree(h);
		return NULL;
	}
	return h;
}

void obs_monitoring_mix_ring_destroy(struct obs_monitoring_mix_ring_handle *handle)
{
	if (!handle) {
		return;
	}
	spsc_fifo_free(&handle->fifo);
	bfree(handle);
}

uint32_t obs_monitoring_mix_ring_write(const struct obs_monitoring_mix_ring_handle *handle, const float *src,
				       uint32_t frames)
{
	if (!handle || !src || frames == 0) {
		return 0;
	}
	struct obs_monitoring_mix_ring_handle *h = (struct obs_monitoring_mix_ring_handle *)(uintptr_t)handle;
	long writable = spsc_fifo_writable_frames(&h->fifo);
	if (writable <= 0) {
		return 0;
	}
	long to_write = (long)frames < writable ? (long)frames : writable;
	spsc_fifo_write(&h->fifo, src, to_write);
	return (uint32_t)to_write;
}

uint32_t obs_monitoring_mix_ring_read(const struct obs_monitoring_mix_ring_handle *handle, float *dst, uint32_t frames)
{
	if (!handle || !dst || frames == 0) {
		return 0;
	}
	struct obs_monitoring_mix_ring_handle *h = (struct obs_monitoring_mix_ring_handle *)(uintptr_t)handle;
	return (uint32_t)spsc_fifo_read(&h->fifo, dst, (long)frames);
}

void obs_monitoring_mix_ring_clear(const struct obs_monitoring_mix_ring_handle *handle)
{
	if (!handle) {
		return;
	}
	struct obs_monitoring_mix_ring_handle *h = (struct obs_monitoring_mix_ring_handle *)(uintptr_t)handle;
	spsc_fifo_clear(&h->fifo);
}

uint32_t obs_monitoring_mix_ring_readable(const struct obs_monitoring_mix_ring_handle *handle)
{
	if (!handle) {
		return 0;
	}
	return (uint32_t)spsc_fifo_readable_frames(&handle->fifo);
}

bool obs_monitoring_mix_ring_is_mirrored(const struct obs_monitoring_mix_ring_handle *handle)
{
	UNUSED_PARAMETER(handle);
	return false;
}
