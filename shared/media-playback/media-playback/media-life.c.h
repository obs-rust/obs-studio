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

/* The media's public lifecycle, moved out of media.c (#7691): the same
 * code, calling the media through struct mp_life_host. The C backend and the
 * reference build it; the hybrid build links rust/obs-media-playback in its
 * place. */

#include "build/media-playback-media-life.pch.h"

struct mp_life_settings mp_life_normalize(struct mp_life_options options)
{
	struct mp_life_settings s;
	s.speed = options.speed;
	/* the cache measures what it decodes */
	s.measure_duration = options.measure_duration && options.is_local_file && !options.full_decode;

	if (!options.is_local_file || s.speed < 1 || s.speed > 200)
		s.speed = 100;

	return s;
}

static inline bool mp_life_init_internal(const struct mp_life_host *h, const struct mp_life_options *options)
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

	if (options->full_decode)
		return true;

	if (!h->create_thread(o)) {
		h->log_failed(o, MP_LIFE_NO_THREAD);
		return false;
	}

	h->set_thread_valid(o);
	return true;
}

bool mp_life_init(const struct mp_life_host *h)
{
	void *o = h->opaque;
	struct mp_life_options options = h->options(o);

	h->prepare(o, mp_life_normalize(options));
	h->register_ffmpeg(o);
	h->start_clock(o);

	if (!mp_life_init_internal(h, &options)) {
		mp_life_free(h);
		return false;
	}

	return true;
}

void mp_life_command(const struct mp_life_host *h, struct mp_life_command command)
{
	void *o = h->opaque;

	h->lock(o);
	h->control(o, command);
	h->unlock(o);

	h->wake(o);
}

static void mp_life_kill_thread(const struct mp_life_host *h)
{
	void *o = h->opaque;

	if (h->thread_valid(o)) {
		struct mp_life_command kill = {.kind = MP_LIFE_KILL};
		mp_life_command(h, kill);

		h->join(o);
	}
}

void mp_life_free(const struct mp_life_host *h)
{
	void *o = h->opaque;
	struct mp_life_command stop = {.kind = MP_LIFE_STOP};

	mp_life_command(h, stop);
	mp_life_kill_thread(h);
	h->free_decoders(o);
	h->free_packets(o);
	h->close_input(o);
	h->destroy_mutex(o);
	h->destroy_sem(o);
	if (h->has_wake(o))
		h->destroy_wake(o);
	h->free_scaler(o);
	h->free_strings(o);
	h->clear(o);
}

void mp_life_preload_frame(const struct mp_life_host *h)
{
	struct mp_life_preload p = h->preload(h->opaque);

	if (p.request_preload && p.thread_valid && p.has_preload_cb) {
		struct mp_life_command preload = {.kind = MP_LIFE_PRELOAD};
		mp_life_command(h, preload);
	}
}

/* In milliseconds of the media, counted from the file's start time like the
 * duration and seeks: the decoded timestamps of an MPEG-TS file can start
 * anywhere. */
int64_t mp_life_current_time(const struct mp_life_host *h)
{
	void *o = h->opaque;

	h->lock(o);
	struct mp_life_position p = h->position(o);
	int64_t t = mp_clock_position_ms(p.base_pts, p.speed, p.start_time);
	h->unlock(o);
	return t;
}

/* The header's duration, or the measured one where that is longer. A file
 * without a duration in its header (AV_NOPTS_VALUE) reports 0. Read with
 * the mutex held: the format context is published under it (#6496), and the
 * header values with it; the context itself is not read, the media thread
 * changes it while reading packets (#6702). */
static int64_t mp_life_duration_locked(const struct mp_life_facts *f)
{
	if (!f->has_fmt)
		return 0;

	return mp_clock_duration(f->header_duration, f->measured_duration);
}

int64_t mp_life_duration(const struct mp_life_host *h)
{
	void *o = h->opaque;

	h->lock(o);
	struct mp_life_facts f = h->facts(o);
	int64_t duration = mp_life_duration_locked(&f);
	h->unlock(o);
	return duration;
}

int64_t mp_life_frames(const struct mp_life_host *h)
{
	void *o = h->opaque;

	h->lock(o);
	struct mp_life_facts f = h->facts(o);
	if (!f.has_fmt) {
		h->unlock(o);
		return 0;
	}

	if (f.video_index < 0) {
		h->unlock(o);
		h->log_no_video(o);
		return 0;
	}

	int64_t duration = mp_life_duration_locked(&f);
	h->unlock(o);

	if (f.nb_frames <= 0)
		h->log_estimate(o);

	return mp_clock_frames(f.nb_frames, duration, f.rate_num, f.rate_den, f.measured_frames);
}
