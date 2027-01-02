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

/* The requests to the media thread (media.c) and to the preload cache's
 * thread (cache.c), which takes the same ones: what mp_media_play(), _stop(),
 * _play_pause(), _seek(), _preload_frame() and the thread's kill set, what
 * one turn of the thread takes from them and acts on, and what a reset and
 * the end of playback change. Plain values: m->mutex (c->mutex in cache.c)
 * guards the struct and stays with the thread, the wakeups, the decoders and
 * the callbacks. Each function is called with that mutex held.
 * The hybrid build links the Rust port (rust/obs-media-playback, #7691); the
 * C backend compiles control.c. */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

struct mp_media_control {
	/* playing: set by a play, cleared by a stop or the end of playback */
	bool active;
	/* a stop the thread has not reported yet */
	bool stopping;
	bool looping;
	/* a reconnect: a failed open is not logged */
	bool reconnecting;
	bool pause;
	/* one-shot commands, cleared when a turn takes them */
	bool reset;
	bool kill;
	bool preload_frame;
	bool reset_ts;
	bool seek;
	/* the seek position in microseconds of the media */
	int64_t seek_pos;
};

/* What one turn of the media thread does, in this order of precedence. */
enum mp_control_action {
	MP_CONTROL_KILL,
	MP_CONTROL_RESET,
	MP_CONTROL_SEEK,
	MP_CONTROL_RESET_TIME,
	MP_CONTROL_PAUSE,
	MP_CONTROL_RUN,
};

struct mp_control_turn {
	enum mp_control_action action;
	/* taken in every turn; the thread acts on it in MP_CONTROL_RUN */
	bool preload_frame;
	/* the pause request as this turn took it; the cache's seek uses it */
	bool pause;
	/* taken in every turn; the thread acts on it in MP_CONTROL_SEEK */
	int64_t seek_pos;
};

struct mp_control_reset {
	/* a stop was pending: the thread reports it unless a play followed */
	bool stopping;
	bool active;
};

/* mp_media_play(): a play while playing restarts the media. */
void mp_control_play(struct mp_media_control *c, bool loop, bool reconnecting);
/* mp_media_stop(): only while playing. */
void mp_control_stop(struct mp_media_control *c);
/* mp_media_play_pause(): only while playing; unpausing resets the clock. */
void mp_control_play_pause(struct mp_media_control *c, bool pause);
/* mp_media_seek(): only while playing, pos_ms in milliseconds. */
void mp_control_seek(struct mp_media_control *c, int64_t pos_ms);
/* mp_media_preload_frame() */
void mp_control_preload_frame(struct mp_media_control *c);
/* mp_media_free(): ends the thread at its next turn. */
void mp_control_kill(struct mp_media_control *c);

/* One turn of the thread: takes the one-shot commands. */
struct mp_control_turn mp_control_take(struct mp_media_control *c);
/* mp_media_reset(): takes the pending stop. */
struct mp_control_reset mp_control_begin_reset(struct mp_media_control *c);
/* mp_media_reset(), after the reset: a play since the stop supersedes it. */
bool mp_control_stop_superseded(const struct mp_media_control *c);
/* The end of the media: without looping, playback stops. Returns looping. */
bool mp_control_end(struct mp_media_control *c);
/* FFmpeg's interrupt callback: the open or read is to be abandoned. */
bool mp_control_interrupted(const struct mp_media_control *c);

#ifdef __cplusplus
}
#endif
