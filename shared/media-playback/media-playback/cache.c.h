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

#include "build/media-playback-cache.pch.h"

extern bool mp_media_init2(mp_media_t *m);
extern bool mp_media_prepare_frames(mp_media_t *m);
extern bool mp_media_eof(mp_media_t *m);
extern void mp_media_next_video(mp_media_t *m, bool preload);
extern void mp_media_next_audio(mp_media_t *m);
extern bool mp_media_reset(mp_media_t *m);

static int64_t base_sys_ts = 0;

_Static_assert(MP_CLOCK_NO_PTS == AV_NOPTS_VALUE, "AV_NOPTS_VALUE");
_Static_assert(MP_CACHE_AUDIO_PLANES == MAX_AV_PLANES, "MAX_AV_PLANES");

/* Every timing decision of the cache thread is in clock.h and cursor.h
 * (#7691): the same clock as media.c's, and the cursor over the cached
 * frames. */

/* The cached frames as the cursor reads them (cursor.h). The thread reads
 * the arrays without the mutex: its own decode filled them before playback
 * started. */
static inline struct mp_cache_frames mp_cache_frames(mp_cache_t *c)
{
	struct mp_cache_frames f = {
		.has_video = c->has_video,
		.v_timestamps = c->video_frames.num ? &c->video_frames.array[0].timestamp : NULL,
		.v_stride = sizeof(struct obs_source_frame),
		.v_count = c->video_frames.num,
		.has_audio = c->has_audio,
		.a_timestamps = c->audio_segments.num ? &c->audio_segments.array[0].timestamp : NULL,
		.a_stride = sizeof(struct obs_source_audio),
		.a_count = c->audio_segments.num,
	};
	return f;
}

/* mp_cache_get_current_time() reads the next timestamps on the caller's
 * thread, under the mutex, as media.c does for its own (#3643, #8336). The
 * cache thread is their only writer, so its own reads need no lock; it
 * holds the mutex for each cursor call that writes them (cursor.h). */
static inline int64_t mp_cache_get_base_pts(mp_cache_t *c)
{
	return mp_clock_base_pts(c->has_video, c->next_v_ts, c->has_audio, c->next_a_ts);
}

static void reset_ts(mp_cache_t *c)
{
	struct mp_cache_frames f = mp_cache_frames(c);

	mp_cache_cursor_reset_ts(&c->cur, &f, os_gettime_ns());
}

/* A request (play, stop, seek, ...) wakes the thread at once, also out of
 * the sleep until the next frame, so it does not wait up to 200 ms (#6564). */
static inline void mp_cache_wake(mp_cache_t *c)
{
	os_sem_post(c->sem);
	if (c->wake)
		os_event_signal(c->wake);
}

static inline bool mp_cache_sleep(mp_cache_t *c)
{
	bool timeout = false;

	/* not a local file: the cache never falls behind its clock by decoding */
	struct mp_clock_wait wait = mp_clock_wait(false, os_gettime_ns(), c->next_ns, c->play_sys_ts);
	c->next_ns = wait.next_ns;
	if (wait.wait_ms) {
		timeout = wait.timeout;
		if (os_event_timedwait(c->wake, wait.wait_ms) == 0)
			timeout = true;
	}

	return timeout;
}

/* The full decode (frame-pump.h) calls the media and the cache through
 * these. */
static struct mp_frame_facts decode_facts(void *o)
{
	mp_cache_t *c = o;
	struct mp_frame_facts facts = {
		.has_video = c->m.has_video,
		.has_audio = c->m.has_audio,
	};
	return facts;
}

static void decode_begin(void *o)
{
	mp_cache_t *c = o;
	c->m.full_decode = true;
}

static void decode_reset(void *o)
{
	mp_cache_t *c = o;
	mp_media_reset(&c->m);
}

static bool decode_eof(void *o)
{
	mp_cache_t *c = o;
	return mp_media_eof(&c->m);
}

static void decode_next_video(void *o)
{
	mp_cache_t *c = o;
	mp_media_next_video(&c->m, false);
}

static void decode_next_audio(void *o)
{
	mp_cache_t *c = o;
	mp_media_next_audio(&c->m);
}

static bool decode_prepare(void *o)
{
	mp_cache_t *c = o;
	return mp_media_prepare_frames(&c->m);
}

static struct mp_frame_end decode_last_video(void *o)
{
	mp_cache_t *c = o;
	struct mp_frame_end end = {0};
	if (c->video_frames.num) {
		struct obs_source_frame *last = &c->video_frames.array[c->video_frames.num - 1];
		end.present = true;
		end.timestamp = (int64_t)last->timestamp;
		end.duration = c->final_v_duration;
	}
	return end;
}

static struct mp_frame_end decode_last_audio(void *o)
{
	mp_cache_t *c = o;
	struct mp_frame_end end = {0};
	if (c->audio_segments.num) {
		struct obs_source_audio *last = &c->audio_segments.array[c->audio_segments.num - 1];
		end.present = true;
		end.timestamp = (int64_t)last->timestamp;
		end.duration = c->final_a_duration;
	}
	return end;
}

static void decode_raise_duration(void *o, int64_t decoded)
{
	mp_cache_t *c = o;
	pthread_mutex_lock(&c->mutex);
	if (decoded > c->media_duration)
		c->media_duration = decoded;
	pthread_mutex_unlock(&c->mutex);
}

static void decode_free(void *o)
{
	mp_cache_t *c = o;
	mp_media_free(&c->m);
}

bool mp_cache_decode(mp_cache_t *c);
bool mp_cache_decode(mp_cache_t *c)
{
	const struct mp_frame_decode_host host = {
		.opaque = c,
		.facts = decode_facts,
		.begin = decode_begin,
		.reset = decode_reset,
		.eof = decode_eof,
		.next_video = decode_next_video,
		.next_audio = decode_next_audio,
		.prepare = decode_prepare,
		.last_video = decode_last_video,
		.last_audio = decode_last_audio,
		.raise_duration = decode_raise_duration,
		.free = decode_free,
	};
	return mp_frame_pump_decode_all(&host);
}

/* The public lifecycle and the send glue (cache-life.h) call the cache
 * through these: c is the cache, info the caller's (mp_cache_init() only). */
struct mp_cache_life_ctx {
	mp_cache_t *c;
	const struct mp_media_info *info;
};

static void *mp_cache_thread_start(void *opaque);
static void fill_video(void *data, struct obs_source_frame *frame);
static void fill_audio(void *data, struct obs_source_audio *audio);

static inline mp_cache_t *life_cache(void *opaque)
{
	return ((struct mp_cache_life_ctx *)opaque)->c;
}

static void life_init_mutex_value(void *opaque)
{
	pthread_mutex_init_value(&life_cache(opaque)->mutex);
}

static bool life_init_media(void *opaque, struct mp_cache_inner inner)
{
	struct mp_cache_life_ctx *ctx = opaque;
	mp_cache_t *c = ctx->c;
	struct mp_media_info info2 = *ctx->info;

	if (inner.fill_callbacks) {
		info2.opaque = c;
		info2.v_cb = fill_video;
		info2.a_cb = fill_audio;
	}
	if (!inner.keep_preload_cb)
		info2.v_preload_cb = NULL;
	if (!inner.keep_seek_cb)
		info2.v_seek_cb = NULL;
	if (!inner.keep_stop_cb)
		info2.stop_cb = NULL;
	info2.full_decode = inner.full_decode;

	return mp_media_init(&c->m, &info2);
}

static bool life_open_media(void *opaque)
{
	return mp_media_init2(&life_cache(opaque)->m);
}

static void life_keep_callbacks(void *opaque)
{
	struct mp_cache_life_ctx *ctx = opaque;
	mp_cache_t *c = ctx->c;
	const struct mp_media_info *info = ctx->info;

	c->opaque = info->opaque;
	c->v_cb = info->v_cb;
	c->a_cb = info->a_cb;
	c->stop_cb = info->stop_cb;
	c->ffmpeg_options = info->ffmpeg_options;
	c->v_seek_cb = info->v_seek_cb;
	c->v_preload_cb = info->v_preload_cb;
	c->request_preload = info->request_preload;
	c->speed = info->speed;
}

static struct mp_cache_media life_media(void *opaque)
{
	const mp_media_t *m = &life_cache(opaque)->m;
	struct mp_cache_media media = {
		.duration = m->fmt->duration,
		.has_video = m->has_video,
		.has_audio = m->has_audio,
	};
	return media;
}

static void life_keep_media(void *opaque, struct mp_cache_media media)
{
	mp_cache_t *c = life_cache(opaque);

	c->media_duration = media.duration;
	c->has_video = media.has_video;
	c->has_audio = media.has_audio;
}

static void life_start_clock(void *opaque)
{
	UNUSED_PARAMETER(opaque);

	if (!base_sys_ts)
		base_sys_ts = (int64_t)os_gettime_ns();
}

static bool life_init_mutex(void *opaque)
{
	return pthread_mutex_init(&life_cache(opaque)->mutex, NULL) == 0;
}

static bool life_init_sem(void *opaque)
{
	return os_sem_init(&life_cache(opaque)->sem, 0) == 0;
}

static bool life_init_wake(void *opaque)
{
	return os_event_init(&life_cache(opaque)->wake, OS_EVENT_TYPE_AUTO) == 0;
}

static void life_log_failed(void *opaque, int failure)
{
	UNUSED_PARAMETER(opaque);

	switch (failure) {
	case MP_LIFE_NO_MUTEX:
		blog(LOG_WARNING, "MP: Failed to init mutex");
		break;
	case MP_LIFE_NO_SEMAPHORE:
		blog(LOG_WARNING, "MP: Failed to init semaphore");
		break;
	case MP_LIFE_NO_WAKE:
		blog(LOG_WARNING, "MP: Failed to init wake event");
		break;
	default:
		blog(LOG_WARNING, "MP: Could not create media thread");
		break;
	}
}

static void life_copy_source(void *opaque)
{
	struct mp_cache_life_ctx *ctx = opaque;
	mp_cache_t *c = ctx->c;
	const struct mp_media_info *info = ctx->info;

	c->path = info->path ? bstrdup(info->path) : NULL;
	c->format_name = info->format ? bstrdup(info->format) : NULL;
}

static bool life_create_thread(void *opaque)
{
	mp_cache_t *c = life_cache(opaque);
	return pthread_create(&c->thread, NULL, mp_cache_thread_start, c) == 0;
}

static void life_set_thread_valid(void *opaque)
{
	life_cache(opaque)->thread_valid = true;
}

static void life_lock(void *opaque)
{
	pthread_mutex_lock(&life_cache(opaque)->mutex);
}

static void life_unlock(void *opaque)
{
	pthread_mutex_unlock(&life_cache(opaque)->mutex);
}

static void life_wake(void *opaque)
{
	mp_cache_wake(life_cache(opaque));
}

static void life_control(void *opaque, struct mp_life_command command)
{
	struct mp_media_control *ctl = &life_cache(opaque)->ctl;

	switch (command.kind) {
	case MP_LIFE_PLAY:
		mp_control_play(ctl, command.looping, command.reconnecting);
		break;
	case MP_LIFE_PLAY_PAUSE:
		mp_control_play_pause(ctl, command.pause);
		break;
	case MP_LIFE_PRELOAD:
		mp_control_preload_frame(ctl);
		break;
	case MP_LIFE_STOP:
		mp_control_stop(ctl);
		break;
	case MP_LIFE_SEEK:
		mp_control_seek(ctl, command.pos);
		break;
	default:
		mp_control_kill(ctl);
		break;
	}
}

static struct mp_life_preload life_preload(void *opaque)
{
	const mp_cache_t *c = life_cache(opaque);
	struct mp_life_preload p = {
		.request_preload = c->request_preload,
		.thread_valid = c->thread_valid,
		.has_preload_cb = c->v_preload_cb != NULL,
	};
	return p;
}

static bool life_thread_valid(void *opaque)
{
	return life_cache(opaque)->thread_valid;
}

static void life_join(void *opaque)
{
	pthread_join(life_cache(opaque)->thread, NULL);
}

static void life_free_media(void *opaque)
{
	mp_media_free(&life_cache(opaque)->m);
}

static size_t life_video_count(void *opaque)
{
	return life_cache(opaque)->video_frames.num;
}

static void life_free_video_frame(void *opaque, size_t index)
{
	obs_source_frame_free(&life_cache(opaque)->video_frames.array[index]);
}

static size_t life_audio_count(void *opaque)
{
	return life_cache(opaque)->audio_segments.num;
}

static void life_free_audio_segment(void *opaque, size_t index)
{
	struct obs_source_audio *a = &life_cache(opaque)->audio_segments.array[index];
	bfree((void *)(uintptr_t)a->data[0]);
}

static void life_free_arrays(void *opaque)
{
	mp_cache_t *c = life_cache(opaque);

	da_free(c->video_frames);
	da_free(c->audio_segments);
}

static void life_free_strings(void *opaque)
{
	mp_cache_t *c = life_cache(opaque);

	bfree(c->path);
	bfree(c->format_name);
}

static void life_destroy_mutex(void *opaque)
{
	pthread_mutex_destroy(&life_cache(opaque)->mutex);
}

static void life_destroy_sem(void *opaque)
{
	os_sem_destroy(life_cache(opaque)->sem);
}

static bool life_has_wake(void *opaque)
{
	return life_cache(opaque)->wake != NULL;
}

static void life_destroy_wake(void *opaque)
{
	os_event_destroy(life_cache(opaque)->wake);
}

static void life_clear(void *opaque)
{
	mp_cache_t *c = life_cache(opaque);
	memset(c, 0, sizeof(*c));
}

static struct mp_cache_position life_position(void *opaque)
{
	mp_cache_t *c = life_cache(opaque);
	struct mp_cache_position p = {
		.base_pts = mp_cache_get_base_pts(c),
		.speed = c->speed,
	};
	return p;
}

static int64_t life_frames(void *opaque)
{
	return (int64_t)life_cache(opaque)->video_frames.num;
}

static int64_t life_duration(void *opaque)
{
	return life_cache(opaque)->media_duration;
}

static struct mp_cache_next life_next_video(void *opaque, bool preload)
{
	mp_cache_t *c = life_cache(opaque);
	struct mp_cache_frames f = mp_cache_frames(c);

	return mp_cache_cursor_next_video(&c->cur, &f, preload, c->v_seek_cb != NULL, c->request_preload, base_sys_ts);
}

static struct mp_cache_next life_next_audio(void *opaque)
{
	mp_cache_t *c = life_cache(opaque);
	struct mp_cache_frames f = mp_cache_frames(c);

	return mp_cache_cursor_next_audio(&c->cur, &f, base_sys_ts);
}

static bool life_has_video_cb(void *opaque)
{
	return life_cache(opaque)->v_cb != NULL;
}

static bool life_has_audio_cb(void *opaque)
{
	return life_cache(opaque)->a_cb != NULL;
}

static void life_send_video(void *opaque, struct mp_cache_next next)
{
	mp_cache_t *c = life_cache(opaque);
	struct obs_source_frame dup = c->video_frames.array[next.index];
	dup.timestamp = next.timestamp;

	switch (next.send) {
	case MP_CACHE_SEND_FRAME:
		c->v_cb(c->opaque, &dup);
		break;
	case MP_CACHE_SEND_SEEK:
		c->v_seek_cb(c->opaque, &dup);
		break;
	case MP_CACHE_SEND_PRELOAD:
		c->v_preload_cb(c->opaque, &dup);
		break;
	case MP_CACHE_SEND_NONE:
		break;
	}
}

static void life_send_audio(void *opaque, struct mp_cache_next next)
{
	mp_cache_t *c = life_cache(opaque);
	struct obs_source_audio dup = c->audio_segments.array[next.index];
	dup.timestamp = next.timestamp;

	c->a_cb(c->opaque, &dup);
}

static void life_video_sent(void *opaque)
{
	mp_cache_t *c = life_cache(opaque);
	struct mp_cache_frames f = mp_cache_frames(c);

	mp_cache_cursor_video_sent(&c->cur, &f);
}

static void life_audio_sent(void *opaque)
{
	mp_cache_t *c = life_cache(opaque);
	struct mp_cache_frames f = mp_cache_frames(c);

	mp_cache_cursor_audio_sent(&c->cur, &f);
}

static bool life_seek(void *opaque, int64_t pos)
{
	mp_cache_t *c = life_cache(opaque);
	struct mp_cache_frames f = mp_cache_frames(c);

	return mp_cache_cursor_seek(&c->cur, &f, pos, c->media_duration, c->speed);
}

static void life_log_invalid_seek(void *opaque)
{
	UNUSED_PARAMETER(opaque);
	blog(LOG_WARNING, "MP: Invalid seek position");
}

static struct mp_cache_life_host mp_cache_life_host(struct mp_cache_life_ctx *ctx)
{
	struct mp_cache_life_host h = {
		.opaque = ctx,
		.init_mutex_value = life_init_mutex_value,
		.init_media = life_init_media,
		.open_media = life_open_media,
		.keep_callbacks = life_keep_callbacks,
		.media = life_media,
		.keep_media = life_keep_media,
		.start_clock = life_start_clock,
		.init_mutex = life_init_mutex,
		.init_sem = life_init_sem,
		.init_wake = life_init_wake,
		.log_failed = life_log_failed,
		.copy_source = life_copy_source,
		.create_thread = life_create_thread,
		.set_thread_valid = life_set_thread_valid,
		.lock = life_lock,
		.unlock = life_unlock,
		.wake = life_wake,
		.control = life_control,
		.preload = life_preload,
		.thread_valid = life_thread_valid,
		.join = life_join,
		.free_media = life_free_media,
		.video_count = life_video_count,
		.free_video_frame = life_free_video_frame,
		.audio_count = life_audio_count,
		.free_audio_segment = life_free_audio_segment,
		.free_arrays = life_free_arrays,
		.free_strings = life_free_strings,
		.destroy_mutex = life_destroy_mutex,
		.destroy_sem = life_destroy_sem,
		.has_wake = life_has_wake,
		.destroy_wake = life_destroy_wake,
		.clear = life_clear,
		.position = life_position,
		.frames = life_frames,
		.duration = life_duration,
		.next_video = life_next_video,
		.next_audio = life_next_audio,
		.has_video_cb = life_has_video_cb,
		.has_audio_cb = life_has_audio_cb,
		.send_video = life_send_video,
		.send_audio = life_send_audio,
		.video_sent = life_video_sent,
		.audio_sent = life_audio_sent,
		.seek = life_seek,
		.log_invalid_seek = life_log_invalid_seek,
	};
	return h;
}

static void seek_to(mp_cache_t *c, int64_t pos)
{
	struct mp_cache_life_ctx ctx = {c, NULL};
	const struct mp_cache_life_host host = mp_cache_life_host(&ctx);
	mp_cache_life_seek_to(&host, pos);
}

static void mp_cache_next_video(mp_cache_t *c, bool preload)
{
	struct mp_cache_life_ctx ctx = {c, NULL};
	const struct mp_cache_life_host host = mp_cache_life_host(&ctx);
	mp_cache_life_send_video(&host, preload);
}

static void mp_cache_next_audio(mp_cache_t *c)
{
	struct mp_cache_life_ctx ctx = {c, NULL};
	const struct mp_cache_life_host host = mp_cache_life_host(&ctx);
	mp_cache_life_send_audio(&host);
}

/* The steps the thread's loop (cache-thread.h) calls. */
static bool host_decode(void *o)
{
	return mp_cache_decode(o);
}

static struct mp_cache_facts host_facts(void *o)
{
	mp_cache_t *c = o;
	struct mp_cache_facts facts = {
		.has_video = c->has_video,
		.has_audio = c->has_audio,
		.has_video_frames = c->video_frames.num != 0,
		.has_seek_cb = c->v_seek_cb != NULL,
		.has_preload_cb = c->v_preload_cb != NULL,
		.has_stop_cb = c->stop_cb != NULL,
	};
	return facts;
}

static struct mp_cache_state host_state(void *o)
{
	mp_cache_t *c = o;
	struct mp_cache_state state;

	pthread_mutex_lock(&c->mutex);
	state.active = c->ctl.active;
	state.pause = c->ctl.pause;
	pthread_mutex_unlock(&c->mutex);
	return state;
}

static bool host_wait(void *o)
{
	mp_cache_t *c = o;
	return os_sem_wait(c->sem) >= 0;
}

static bool host_sleep(void *o)
{
	return mp_cache_sleep(o);
}

static struct mp_control_turn host_take(void *o)
{
	mp_cache_t *c = o;

	pthread_mutex_lock(&c->mutex);
	struct mp_control_turn turn = mp_control_take(&c->ctl);
	pthread_mutex_unlock(&c->mutex);
	return turn;
}

static void host_reset_ts(void *o)
{
	reset_ts(o);
}

static void host_seek_to(void *o, int64_t pos)
{
	seek_to(o, pos);
}

static void host_seek_next_ts(void *o)
{
	mp_cache_t *c = o;
	c->seek_next_ts = true;
}

static void host_due_now(void *o)
{
	mp_cache_t *c = o;
	c->next_ns = 0;
}

static void host_next_video(void *o, bool preload)
{
	mp_cache_next_video(o, preload);
}

static void host_next_audio(void *o)
{
	mp_cache_next_audio(o);
}

static void host_send_preload_frame(void *o)
{
	mp_cache_t *c = o;
	c->v_preload_cb(c->opaque, &c->video_frames.array[0]);
}

static bool host_reach_end(void *o)
{
	mp_cache_t *c = o;
	struct mp_cache_frames f = mp_cache_frames(c);

	return mp_cache_cursor_reach_end(&c->cur, &f);
}

static bool host_looping(void *o)
{
	mp_cache_t *c = o;

	pthread_mutex_lock(&c->mutex);
	bool looping = c->ctl.looping;
	pthread_mutex_unlock(&c->mutex);
	return looping;
}

static void host_hold(void *o)
{
	mp_cache_t *c = o;
	mp_cache_cursor_hold(&c->cur, obs_get_frame_interval_ns());
}

static bool host_ended(void *o)
{
	mp_cache_t *c = o;
	struct mp_cache_frames f = mp_cache_frames(c);

	return mp_cache_cursor_ended(&c->cur, &f);
}

static void host_end(void *o)
{
	mp_cache_t *c = o;

	pthread_mutex_lock(&c->mutex);
	mp_control_end(&c->ctl);
	pthread_mutex_unlock(&c->mutex);
}

static int64_t host_begin_restart(void *o)
{
	mp_cache_t *c = o;
	struct mp_cache_frames f = mp_cache_frames(c);

	return mp_cache_cursor_begin_restart(&c->cur, &f);
}

/* The restart writes the next timestamps (cursor.h). */
static struct mp_control_reset host_restart(void *o, int64_t offset)
{
	mp_cache_t *c = o;
	struct mp_cache_frames f = mp_cache_frames(c);

	pthread_mutex_lock(&c->mutex);
	struct mp_control_reset pending = mp_control_begin_reset(&c->ctl);
	mp_cache_cursor_restart(&c->cur, &f, pending.active, offset, os_gettime_ns());
	pthread_mutex_unlock(&c->mutex);
	return pending;
}

static void host_clear_pause(void *o)
{
	mp_cache_t *c = o;
	c->ctl.pause = false;
}

static bool host_stop_superseded(void *o)
{
	mp_cache_t *c = o;

	pthread_mutex_lock(&c->mutex);
	bool superseded = mp_control_stop_superseded(&c->ctl);
	pthread_mutex_unlock(&c->mutex);
	return superseded;
}

static void host_report_stop(void *o)
{
	mp_cache_t *c = o;
	c->stop_cb(c->opaque);
}

static void host_advance(void *o)
{
	mp_cache_t *c = o;
	struct mp_cache_frames f = mp_cache_frames(c);

	mp_cache_cursor_advance(&c->cur, &f);
}

static void *mp_cache_thread_start(void *opaque)
{
	mp_cache_t *c = opaque;
	const struct mp_cache_host host = {
		.opaque = c,
		.decode = host_decode,
		.facts = host_facts,
		.state = host_state,
		.wait = host_wait,
		.sleep = host_sleep,
		.take = host_take,
		.reset_ts = host_reset_ts,
		.seek_to = host_seek_to,
		.seek_next_ts = host_seek_next_ts,
		.due_now = host_due_now,
		.next_video = host_next_video,
		.next_audio = host_next_audio,
		.send_preload_frame = host_send_preload_frame,
		.reach_end = host_reach_end,
		.looping = host_looping,
		.hold = host_hold,
		.ended = host_ended,
		.end = host_end,
		.begin_restart = host_begin_restart,
		.restart = host_restart,
		.clear_pause = host_clear_pause,
		.stop_superseded = host_stop_superseded,
		.report_stop = host_report_stop,
		.advance = host_advance,
	};

	os_set_thread_name("mp_cache_thread");

	if (!mp_cache_thread_run(&host)) {
		if (c->stop_cb) {
			c->stop_cb(c->opaque);
		}
	}

	return NULL;
}

/* The decoded timestamps count from the file's start time, which can be
 * anywhere (MPEG-TS); the cached frames count from 0 like the media time and
 * seek positions. Decoded pts are in nanoseconds and scaled by the speed. */
static inline uint64_t cache_timestamp(mp_cache_t *c, uint64_t decoded)
{
	int64_t start_ns = av_rescale_q(c->m.start_time * 1000, (AVRational){1, c->m.speed}, (AVRational){1, 100});
	return mp_clock_cache_ts(decoded, start_ns);
}

static void fill_video(void *data, struct obs_source_frame *frame)
{
	mp_cache_t *c = data;
	struct obs_source_frame dup;

	obs_source_frame_init(&dup, frame->format, frame->width, frame->height);
	obs_source_frame_copy(&dup, frame);

	dup.timestamp = cache_timestamp(c, frame->timestamp);

	c->final_v_duration = c->m.v.last_duration;

	/* mp_cache_get_frames() reads the count on the caller's thread (#8336). */
	pthread_mutex_lock(&c->mutex);
	da_push_back(c->video_frames, &dup);
	pthread_mutex_unlock(&c->mutex);
}

static void fill_audio(void *data, struct obs_source_audio *audio)
{
	mp_cache_t *c = data;
	struct obs_source_audio dup = *audio;
	dup.timestamp = cache_timestamp(c, audio->timestamp);

	size_t size = get_total_audio_size(dup.format, dup.speakers, dup.frames);
	uint8_t *out = bmalloc(size);
	dup.data[0] = out;

	struct mp_cache_audio_layout layout = mp_cache_life_audio_layout(
		get_audio_planes(dup.format, dup.speakers), size, get_audio_bytes_per_channel(dup.format), dup.frames);

	for (size_t i = 0; i < layout.planes; i++) {
		if (i > 0)
			dup.data[i] = out + layout.offset[i];

		memcpy(out + layout.offset[i], audio->data[i], layout.size[i]);
	}

	c->final_a_duration = c->m.a.last_duration;

	da_push_back(c->audio_segments, &dup);
}

bool mp_cache_init(mp_cache_t *c, const struct mp_media_info *info)
{
	struct mp_cache_life_ctx ctx = {c, info};
	const struct mp_cache_life_host host = mp_cache_life_host(&ctx);
	return mp_cache_life_init(&host);
}

void mp_cache_free(mp_cache_t *c)
{
	if (!c)
		return;

	struct mp_cache_life_ctx ctx = {c, NULL};
	const struct mp_cache_life_host host = mp_cache_life_host(&ctx);
	mp_cache_life_free(&host);
}

static void mp_cache_command(mp_cache_t *c, struct mp_life_command command)
{
	struct mp_cache_life_ctx ctx = {c, NULL};
	const struct mp_cache_life_host host = mp_cache_life_host(&ctx);
	mp_cache_life_command(&host, command);
}

void mp_cache_play(mp_cache_t *c, bool loop)
{
	/* A play while playing restarts the cache. A stop the thread has not
	 * handled yet still resets it, but playback starts again, so it must not
	 * report that it stopped. */
	struct mp_life_command command = {.kind = MP_LIFE_PLAY, .looping = loop, .reconnecting = false};
	mp_cache_command(c, command);
}

void mp_cache_play_pause(mp_cache_t *c, bool pause)
{
	struct mp_life_command command = {.kind = MP_LIFE_PLAY_PAUSE, .pause = pause};
	mp_cache_command(c, command);
}

void mp_cache_stop(mp_cache_t *c)
{
	struct mp_life_command command = {.kind = MP_LIFE_STOP};
	mp_cache_command(c, command);
}

void mp_cache_preload_frame(mp_cache_t *c)
{
	struct mp_cache_life_ctx ctx = {c, NULL};
	const struct mp_cache_life_host host = mp_cache_life_host(&ctx);
	mp_cache_life_preload_frame(&host);
}

int64_t mp_cache_get_current_time(mp_cache_t *c)
{
	struct mp_cache_life_ctx ctx = {c, NULL};
	const struct mp_cache_life_host host = mp_cache_life_host(&ctx);
	return mp_cache_life_current_time(&host);
}

void mp_cache_seek(mp_cache_t *c, int64_t pos)
{
	struct mp_life_command command = {.kind = MP_LIFE_SEEK, .pos = pos};
	mp_cache_command(c, command);
}

int64_t mp_cache_get_frames(mp_cache_t *c)
{
	struct mp_cache_life_ctx ctx = {c, NULL};
	const struct mp_cache_life_host host = mp_cache_life_host(&ctx);
	return mp_cache_life_frames(&host);
}

int64_t mp_cache_get_duration(mp_cache_t *c)
{
	struct mp_cache_life_ctx ctx = {c, NULL};
	const struct mp_cache_life_host host = mp_cache_life_host(&ctx);
	return mp_cache_life_duration(&host);
}
