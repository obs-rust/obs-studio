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

/* The requests to the media thread of media.c, moved out of it (#7691): the
 * same code, on the struct that media.c guards with m->mutex. The preload
 * cache (cache.c) takes the same requests, under c->mutex. The C backend
 * and the reference build it; the hybrid build links rust/obs-media-playback
 * in its place. */

#include "build/media-playback-control.pch.h"

void mp_control_play(struct mp_media_control *c, bool loop, bool reconnecting)
{
	if (c->active)
		c->reset = true;

	/* A stop the thread has not handled yet still resets the media, but
	 * playback starts again, so it must not report that it stopped. */
	c->stopping = false;
	c->looping = loop;
	c->active = true;
	c->reconnecting = reconnecting;
}

void mp_control_stop(struct mp_media_control *c)
{
	if (c->active) {
		c->reset = true;
		c->active = false;
		c->stopping = true;
	}
}

void mp_control_play_pause(struct mp_media_control *c, bool pause)
{
	if (c->active) {
		c->pause = pause;
		c->reset_ts = !pause;
	}
}

void mp_control_seek(struct mp_media_control *c, int64_t pos_ms)
{
	if (c->active) {
		c->seek = true;
		c->seek_pos = pos_ms * 1000;
	}
}

void mp_control_preload_frame(struct mp_media_control *c)
{
	c->preload_frame = true;
}

void mp_control_kill(struct mp_media_control *c)
{
	c->kill = true;
}

struct mp_control_turn mp_control_take(struct mp_media_control *c)
{
	bool reset, kill, seek, pause, reset_time, preload_frame;
	int64_t seek_pos;

	reset = c->reset;
	kill = c->kill;
	c->reset = false;
	c->kill = false;

	preload_frame = c->preload_frame;
	pause = c->pause;
	seek_pos = c->seek_pos;
	seek = c->seek;
	reset_time = c->reset_ts;
	c->preload_frame = false;
	c->seek = false;
	c->reset_ts = false;

	struct mp_control_turn turn = {.action = MP_CONTROL_RUN,
				       .preload_frame = preload_frame,
				       .pause = pause,
				       .seek_pos = seek_pos};

	if (kill)
		turn.action = MP_CONTROL_KILL;
	else if (reset)
		turn.action = MP_CONTROL_RESET;
	else if (seek)
		turn.action = MP_CONTROL_SEEK;
	else if (reset_time)
		turn.action = MP_CONTROL_RESET_TIME;
	else if (pause)
		turn.action = MP_CONTROL_PAUSE;
	return turn;
}

struct mp_control_reset mp_control_begin_reset(struct mp_media_control *c)
{
	struct mp_control_reset reset = {.stopping = c->stopping, .active = c->active};

	c->stopping = false;
	return reset;
}

/* A Play after the stop flag was read (Stop and Play on the same tick)
 * starts playback again: the stop is superseded and must not be reported,
 * or the source reports a playing media as ended (#7000). */
bool mp_control_stop_superseded(const struct mp_media_control *c)
{
	return c->active;
}

bool mp_control_end(struct mp_media_control *c)
{
	bool looping = c->looping;

	if (!looping) {
		c->active = false;
		c->stopping = true;
	}
	return looping;
}

bool mp_control_interrupted(const struct mp_media_control *c)
{
	return c->kill || c->stopping;
}
