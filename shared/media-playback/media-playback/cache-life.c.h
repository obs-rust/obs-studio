/*
 * Copyright (c) 2023 Lain Bailey <lain@obsproject.com>
 *
 * Permission to use, copy, modify, and distribute this software for any
 * purpose with or without fee is hereby granted, provided that the above
 * copyright notice and this permission notice appear in all copies.
 *
 * THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
 * WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
 * MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
 * ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
 * WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
 * ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
 * OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
 */

/* The preload cache's public lifecycle and send glue, moved out of cache.c
 * (#7691): the same code, calling the cache through
 * struct mp_cache_life_host. The C backend and the reference build it; the
 * hybrid build links rust/obs-media-playback in its place. */

#include "build/media-playback-cache-life.pch.h"

static inline bool mp_cache_life_init_internal(const struct mp_cache_life_host *h)
{
	void *o = h->opaque;

	if (!h->init_mutex(o)) {
		h->log_failed(o, MP_LIFE_NO_MUTEX);
		return false;
	}
	if (!h->init_sem(o)) {
		h->log_failed(o, MP_LIFE_NO_SEMAPHORE);
		return false;
	}
	if (!h->init_wake(o)) {
		h->log_failed(o, MP_LIFE_NO_WAKE);
		return false;
	}

	h->copy_source(o);

	if (!h->create_thread(o)) {
		h->log_failed(o, MP_LIFE_NO_THREAD);
		return false;
	}

	h->set_thread_valid(o);
	return true;
}

bool mp_cache_life_init(const struct mp_cache_life_host *h)
{
	void *o = h->opaque;
	struct mp_cache_inner inner = {
		.fill_callbacks = true,
		.keep_preload_cb = false,
		.keep_seek_cb = false,
		.keep_stop_cb = false,
		.full_decode = true,
	};

	h->init_mutex_value(o);

	if (!h->init_media(o, inner)) {
		mp_cache_life_free(h);
		return false;
	}
	if (!h->open_media(o)) {
		mp_cache_life_free(h);
		return false;
	}

	h->keep_callbacks(o);

	struct mp_cache_media m = h->media(o);
	m.duration = m.duration != MP_CLOCK_NO_PTS ? m.duration : 0;
	h->keep_media(o, m);

	h->start_clock(o);

	if (!mp_cache_life_init_internal(h)) {
		mp_cache_life_free(h);
		return false;
	}

	return true;
}

void mp_cache_life_command(const struct mp_cache_life_host *h, struct mp_life_command command)
{
	void *o = h->opaque;

	h->lock(o);
	h->control(o, command);
	h->unlock(o);

	h->wake(o);
}

static void mp_cache_life_kill_thread(const struct mp_cache_life_host *h)
{
	void *o = h->opaque;

	if (h->thread_valid(o)) {
		struct mp_life_command kill = {.kind = MP_LIFE_KILL};
		mp_cache_life_command(h, kill);

		h->join(o);
	}
}

void mp_cache_life_free(const struct mp_cache_life_host *h)
{
	void *o = h->opaque;
	struct mp_life_command stop = {.kind = MP_LIFE_STOP};

	mp_cache_life_command(h, stop);
	mp_cache_life_kill_thread(h);

	h->free_media(o);

	size_t frames = h->video_count(o);
	for (size_t i = 0; i < frames; i++)
		h->free_video_frame(o, i);
	size_t segments = h->audio_count(o);
	for (size_t i = 0; i < segments; i++)
		h->free_audio_segment(o, i);
	h->free_arrays(o);

	h->free_strings(o);
	h->destroy_mutex(o);
	h->destroy_sem(o);
	if (h->has_wake(o))
		h->destroy_wake(o);
	h->clear(o);
}

void mp_cache_life_preload_frame(const struct mp_cache_life_host *h)
{
	struct mp_life_preload p = h->preload(h->opaque);

	if (p.request_preload && p.thread_valid && p.has_preload_cb) {
		struct mp_life_command preload = {.kind = MP_LIFE_PRELOAD};
		mp_cache_life_command(h, preload);
	}
}

int64_t mp_cache_life_current_time(const struct mp_cache_life_host *h)
{
	void *o = h->opaque;

	h->lock(o);
	struct mp_cache_position p = h->position(o);
	int64_t t = p.base_pts * (int64_t)p.speed / 100000000LL;
	h->unlock(o);
	return t;
}

int64_t mp_cache_life_frames(const struct mp_cache_life_host *h)
{
	void *o = h->opaque;

	h->lock(o);
	int64_t frames = h->frames(o);
	h->unlock(o);
	return frames;
}

int64_t mp_cache_life_duration(const struct mp_cache_life_host *h)
{
	void *o = h->opaque;

	h->lock(o);
	int64_t duration = h->duration(o);
	h->unlock(o);
	return duration;
}

void mp_cache_life_send_video(const struct mp_cache_life_host *h, bool preload)
{
	void *o = h->opaque;
	struct mp_cache_next next = h->next_video(o, preload);

	switch (next.send) {
	case MP_CACHE_SEND_FRAME:
		if (h->has_video_cb(o))
			h->send_video(o, next);

		h->lock(o);
		h->video_sent(o);
		h->unlock(o);
		break;
	case MP_CACHE_SEND_SEEK:
	case MP_CACHE_SEND_PRELOAD:
		h->send_video(o, next);
		break;
	case MP_CACHE_SEND_NONE:
		break;
	}
}

void mp_cache_life_send_audio(const struct mp_cache_life_host *h)
{
	void *o = h->opaque;
	struct mp_cache_next next = h->next_audio(o);

	if (next.send != MP_CACHE_SEND_FRAME)
		return;

	if (h->has_audio_cb(o))
		h->send_audio(o, next);

	h->lock(o);
	h->audio_sent(o);
	h->unlock(o);
}

void mp_cache_life_seek_to(const struct mp_cache_life_host *h, int64_t pos)
{
	void *o = h->opaque;

	h->lock(o);
	bool valid = h->seek(o, pos);
	h->unlock(o);

	if (!valid)
		h->log_invalid_seek(o);
}

/* Planar audio: each plane after the one before, size bytes each; packed:
 * all of it in one copy. A segment has no more planes than MAX_AV_PLANES
 * (get_audio_planes()). */
struct mp_cache_audio_layout mp_cache_life_audio_layout(size_t planes, size_t total, size_t bytes_per_channel,
							uint32_t frames)
{
	struct mp_cache_audio_layout l = {0};

	if (planes > 1) {
		size_t size = bytes_per_channel * frames;
		size_t out = 0;

		if (planes > MP_CACHE_AUDIO_PLANES)
			planes = MP_CACHE_AUDIO_PLANES;

		for (size_t i = 0; i < planes; i++) {
			l.offset[i] = out;
			l.size[i] = size;
			out += size;
		}
		l.planes = planes;
	} else {
		l.planes = 1;
		l.size[0] = total;
	}

	return l;
}
