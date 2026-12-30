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

static bool mp_cache_reset(mp_cache_t *c);

static int64_t base_sys_ts = 0;

#define v_eof(c) (c->cur_v_idx == c->video_frames.num)
#define a_eof(c) (c->cur_a_idx == c->audio_segments.num)

/* Every timing decision of the cache thread is in clock.h (#7691): the same
 * clock as media.c's, and mp_clock_seek* and mp_clock_next_ts/cache_ts for
 * the cached frames. */

static inline int64_t mp_cache_get_next_min_pts(mp_cache_t *c)
{
	return mp_clock_min_pts(c->has_video && !v_eof(c), c->next_v_ts, c->has_audio && !a_eof(c), c->next_a_ts);
}

static inline int64_t mp_cache_get_base_pts(mp_cache_t *c)
{
	return mp_clock_base_pts(c->has_video, c->next_v_ts, c->has_audio, c->next_a_ts);
}

/* The status getters read the next timestamps on the caller's thread, under
 * the mutex, as media.c does for its own (#3643, #8336). The cache thread is
 * their only writer, so its own reads need no lock. */
static inline void set_next_v_ts(mp_cache_t *c, int64_t ts)
{
	pthread_mutex_lock(&c->mutex);
	c->next_v_ts = ts;
	pthread_mutex_unlock(&c->mutex);
}

static inline void set_next_a_ts(mp_cache_t *c, int64_t ts)
{
	pthread_mutex_lock(&c->mutex);
	c->next_a_ts = ts;
	pthread_mutex_unlock(&c->mutex);
}

static void reset_ts(mp_cache_t *c)
{
	c->base_ts += mp_cache_get_base_pts(c);
	c->play_sys_ts = (int64_t)os_gettime_ns();
	c->start_ts = c->next_pts_ns = mp_cache_get_next_min_pts(c);
	c->next_ns = 0;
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

static bool mp_cache_eof(mp_cache_t *c)
{
	bool v_ended = !c->has_video || v_eof(c);
	bool a_ended = !c->has_audio || a_eof(c);
	bool eof = v_ended && a_ended;

	if (!eof)
		return false;

	pthread_mutex_lock(&c->mutex);
	if (!c->looping) {
		c->active = false;
		c->stopping = true;
	}
	pthread_mutex_unlock(&c->mutex);

	mp_cache_reset(c);
	return true;
}

bool mp_cache_decode(mp_cache_t *c);
bool mp_cache_decode(mp_cache_t *c)
{
	mp_media_t *m = &c->m;
	bool success = false;

	m->full_decode = true;

	mp_media_reset(m);

	while (!mp_media_eof(m)) {
		if (m->has_video)
			mp_media_next_video(m, false);
		if (m->has_audio)
			mp_media_next_audio(m);

		if (!mp_media_prepare_frames(m))
			goto fail;
	}

	success = true;

	/* The header's duration can be shorter than the file or missing; a
	 * Stinger times its transition with it, so use what was decoded where
	 * that is longer. */
	int64_t end_ns = 0;
	if (c->video_frames.num) {
		struct obs_source_frame *last = &c->video_frames.array[c->video_frames.num - 1];
		end_ns = (int64_t)last->timestamp + c->final_v_duration;
	}
	if (c->audio_segments.num) {
		struct obs_source_audio *last = &c->audio_segments.array[c->audio_segments.num - 1];
		int64_t a_end_ns = (int64_t)last->timestamp + c->final_a_duration;
		if (a_end_ns > end_ns)
			end_ns = a_end_ns;
	}
	int64_t decoded = end_ns / 1000;

	pthread_mutex_lock(&c->mutex);
	if (decoded > c->media_duration)
		c->media_duration = decoded;
	pthread_mutex_unlock(&c->mutex);

fail:
	mp_media_free(m);
	return success;
}

static void seek_to(mp_cache_t *c, int64_t pos)
{
	size_t new_v_idx = 0;
	size_t new_a_idx = 0;

	if (pos > c->media_duration) {
		blog(LOG_WARNING, "MP: Invalid seek position");
		return;
	}

	int64_t pos_ns = mp_clock_seek_ns(pos, c->speed);

	if (c->has_video && c->video_frames.num) {
		struct mp_clock_seek seek = mp_clock_seek(&c->video_frames.array[0].timestamp,
							  sizeof(struct obs_source_frame), c->video_frames.num, pos_ns,
							  c->final_v_duration);
		new_v_idx = seek.index;
		set_next_v_ts(c, seek.next_ts);
	}
	if (c->has_audio && c->audio_segments.num) {
		struct mp_clock_seek seek = mp_clock_seek(&c->audio_segments.array[0].timestamp,
							  sizeof(struct obs_source_audio), c->audio_segments.num,
							  pos_ns, c->final_a_duration);
		new_a_idx = seek.index;
		set_next_a_ts(c, seek.next_ts);
	}

	c->cur_v_idx = c->next_v_idx = new_v_idx;
	c->cur_a_idx = c->next_a_idx = new_a_idx;
}

static inline bool mp_media_can_play_video(mp_cache_t *c)
{
	return mp_clock_can_play(false, !v_eof(c), c->next_v_ts, c->next_pts_ns);
}

static inline bool mp_media_can_play_audio(mp_cache_t *c)
{
	return mp_clock_can_play(false, !a_eof(c), c->next_a_ts, c->next_pts_ns);
}

static inline void calc_next_v_ts(mp_cache_t *c, struct obs_source_frame *frame)
{
	bool has_next = c->next_v_idx < c->video_frames.num;
	uint64_t next_ts = has_next ? c->video_frames.array[c->next_v_idx].timestamp : 0;

	set_next_v_ts(c, mp_clock_next_ts(c->next_v_ts, has_next, next_ts, frame->timestamp, c->final_v_duration));
}

static inline void calc_next_a_ts(mp_cache_t *c, struct obs_source_audio *audio)
{
	bool has_next = c->next_a_idx < c->audio_segments.num;
	uint64_t next_ts = has_next ? c->audio_segments.array[c->next_a_idx].timestamp : 0;

	set_next_a_ts(c, mp_clock_next_ts(c->next_a_ts, has_next, next_ts, audio->timestamp, c->final_a_duration));
}

static inline uint64_t mp_cache_frame_ts(mp_cache_t *c, uint64_t timestamp)
{
	return mp_clock_frame_ts(false, (int64_t)timestamp, c->base_ts, c->start_ts, c->play_sys_ts, base_sys_ts);
}

static void mp_cache_next_video(mp_cache_t *c, bool preload)
{
	/* eof check */
	if (c->next_v_idx == c->video_frames.num) {
		if (mp_media_can_play_video(c))
			c->cur_v_idx = c->next_v_idx;
		return;
	}

	struct obs_source_frame *frame = &c->video_frames.array[c->next_v_idx];
	struct obs_source_frame dup = *frame;

	dup.timestamp = mp_cache_frame_ts(c, dup.timestamp);

	if (!preload) {
		if (!mp_media_can_play_video(c))
			return;

		if (c->v_cb)
			c->v_cb(c->opaque, &dup);

		if (c->cur_v_idx < c->next_v_idx)
			++c->cur_v_idx;
		++c->next_v_idx;
		calc_next_v_ts(c, frame);
	} else {
		if (c->seek_next_ts && c->v_seek_cb) {
			c->v_seek_cb(c->opaque, &dup);
		} else if (!c->request_preload) {
			c->v_preload_cb(c->opaque, &dup);
		}
	}
}

static void mp_cache_next_audio(mp_cache_t *c)
{
	/* eof check */
	if (c->next_a_idx == c->audio_segments.num) {
		if (mp_media_can_play_audio(c))
			c->cur_a_idx = c->next_a_idx;
		return;
	}

	if (!mp_media_can_play_audio(c))
		return;

	struct obs_source_audio *audio = &c->audio_segments.array[c->next_a_idx];
	struct obs_source_audio dup = *audio;

	dup.timestamp = mp_cache_frame_ts(c, dup.timestamp);
	if (c->a_cb)
		c->a_cb(c->opaque, &dup);

	if (c->cur_a_idx < c->next_a_idx)
		++c->cur_a_idx;
	++c->next_a_idx;
	calc_next_a_ts(c, audio);
}

/* As in media.c: playback that ends without looping keeps its last frame up
 * until libobs has shown it. The cache has already waited for that frame's
 * own duration when it gets here, but stopping clears the source (with
 * "Show nothing when playback ends"), which drops the frames libobs has not
 * shown yet. libobs shows a buffered async frame up to one frame interval
 * plus one output frame after it is output, so wait for that, and one more
 * output frame for jitter. */
static bool mp_cache_hold_last_frame(mp_cache_t *c)
{
	bool v_ended = !c->has_video || v_eof(c);
	bool a_ended = !c->has_audio || a_eof(c);

	if (!v_ended || !a_ended) {
		c->last_frame_held = false;
		return false;
	}
	if (c->last_frame_held)
		return false;
	c->last_frame_held = true;

	pthread_mutex_lock(&c->mutex);
	bool looping = c->looping;
	pthread_mutex_unlock(&c->mutex);
	if (looping || !c->has_video)
		return false;

	/* The cache has already waited for the last frame's own duration, so no
	 * span is left before it: only the video interval and the output frames
	 * count. */
	c->next_ns += (uint64_t)mp_clock_hold(0, 0, true, c->final_v_duration, obs_get_frame_interval_ns());
	return true;
}

static bool mp_cache_reset(mp_cache_t *c)
{
	bool stopping;
	bool active;

	int64_t next_ts = mp_cache_get_base_pts(c);
	int64_t offset = next_ts - c->next_pts_ns;

	c->eof = false;
	c->base_ts += next_ts;
	c->seek_next_ts = false;

	seek_to(c, 0);

	pthread_mutex_lock(&c->mutex);
	stopping = c->stopping;
	active = c->active;
	c->stopping = false;
	pthread_mutex_unlock(&c->mutex);

	/* A stream whose decoder opened can still decode to no frames (an
	 * audio track with no packets): it stays at its end.
	 *
	 * The next timestamps are those of frame 0, the frame that plays next,
	 * as before the first play: sending it moves them on to frame 1. Frame
	 * 1's here put every later pass one frame ahead, in the time reported
	 * and in the next loop's base, which left a frame-long gap in the
	 * timestamps at each loop (#8337). */
	if (c->has_video && c->video_frames.num) {
		c->cur_v_idx = c->next_v_idx = 0;
		set_next_v_ts(c, (int64_t)c->video_frames.array[0].timestamp);
	}
	if (c->has_audio && c->audio_segments.num) {
		c->cur_a_idx = c->next_a_idx = 0;
		set_next_a_ts(c, (int64_t)c->audio_segments.array[0].timestamp);
	}

	if (active) {
		if (!c->play_sys_ts)
			c->play_sys_ts = (int64_t)os_gettime_ns();
		c->start_ts = c->next_pts_ns = mp_cache_get_next_min_pts(c);
		c->next_ns = mp_clock_shift(c->next_ns, offset);
	} else {
		c->start_ts = c->next_pts_ns = mp_cache_get_next_min_pts(c);
		c->play_sys_ts = (int64_t)os_gettime_ns();
		c->next_ns = 0;
	}

	c->pause = false;

	if (!active && c->v_preload_cb)
		mp_cache_next_video(c, true);

	/* A Play after the stop flag was read above (Stop and Play on the
	 * same tick) starts playback again: the stop is superseded and must
	 * not be reported, or the source reports a playing media as ended
	 * (#7000). mp_cache_play() sets active under the mutex. */
	if (stopping) {
		pthread_mutex_lock(&c->mutex);
		stopping = !c->active;
		pthread_mutex_unlock(&c->mutex);
	}
	if (stopping && c->stop_cb)
		c->stop_cb(c->opaque);
	return true;
}

static void mp_cache_calc_next_ns(mp_cache_t *c)
{
	int64_t min_next_ns = mp_cache_get_next_min_pts(c);

	c->next_ns += mp_clock_advance(min_next_ns, c->next_pts_ns, c->seek_next_ts);
	c->seek_next_ts = false;
	c->next_pts_ns = min_next_ns;
}

static inline bool mp_cache_thread(mp_cache_t *c)
{
	os_set_thread_name("mp_cache_thread");

	if (!mp_cache_decode(c)) {
		return false;
	}

	for (;;) {
		bool reset, kill, is_active, seek, pause, reset_time, preload_frame;
		int64_t seek_pos;
		bool timeout = false;

		pthread_mutex_lock(&c->mutex);
		is_active = c->active;
		pause = c->pause;
		pthread_mutex_unlock(&c->mutex);

		if (!is_active || pause) {
			if (os_sem_wait(c->sem) < 0)
				return false;
			if (pause)
				reset_ts(c);
		} else {
			timeout = mp_cache_sleep(c);
		}

		pthread_mutex_lock(&c->mutex);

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

		pthread_mutex_unlock(&c->mutex);

		if (kill) {
			break;
		}
		if (reset) {
			mp_cache_reset(c);
			continue;
		}

		if (seek) {
			c->seek_next_ts = true;
			seek_to(c, seek_pos);
			/* the seek frame is due now, not at the old next frame (#6564) */
			c->next_ns = 0;
			/* As in media.c, publish the seek frame only while paused. */
			if (pause && c->has_video && c->v_seek_cb)
				mp_cache_next_video(c, true);
			continue;
		}

		if (reset_time) {
			reset_ts(c);
			continue;
		}

		if (pause)
			continue;

		if (preload_frame && c->video_frames.num)
			c->v_preload_cb(c->opaque, &c->video_frames.array[0]);

		/* frames are ready */
		if (is_active && !timeout) {
			if (c->has_video)
				mp_cache_next_video(c, false);
			if (c->has_audio)
				mp_cache_next_audio(c);

			if (mp_cache_hold_last_frame(c))
				continue;
			if (mp_cache_eof(c))
				continue;

			mp_cache_calc_next_ns(c);
		}
	}

	return true;
}

static void *mp_cache_thread_start(void *opaque)
{
	mp_cache_t *c = opaque;

	if (!mp_cache_thread(c)) {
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
	dup.data[0] = bmalloc(size);

	size_t planes = get_audio_planes(dup.format, dup.speakers);
	if (planes > 1) {
		size = get_audio_bytes_per_channel(dup.format) * dup.frames;
		uint8_t *out = (uint8_t *)(uintptr_t)dup.data[0];

		for (size_t i = 0; i < planes; i++) {
			if (i > 0)
				dup.data[i] = out;

			memcpy(out, audio->data[i], size);
			out += size;
		}
	} else {
		memcpy((uint8_t *)(uintptr_t)dup.data[0], audio->data[0], size);
	}

	c->final_a_duration = c->m.a.last_duration;

	da_push_back(c->audio_segments, &dup);
}

static inline bool mp_cache_init_internal(mp_cache_t *c, const struct mp_media_info *info)
{
	if (pthread_mutex_init(&c->mutex, NULL) != 0) {
		blog(LOG_WARNING, "MP: Failed to init mutex");
		return false;
	}
	if (os_sem_init(&c->sem, 0) != 0) {
		blog(LOG_WARNING, "MP: Failed to init semaphore");
		return false;
	}
	if (os_event_init(&c->wake, OS_EVENT_TYPE_AUTO) != 0) {
		blog(LOG_WARNING, "MP: Failed to init wake event");
		return false;
	}

	c->path = info->path ? bstrdup(info->path) : NULL;
	c->format_name = info->format ? bstrdup(info->format) : NULL;

	if (pthread_create(&c->thread, NULL, mp_cache_thread_start, c) != 0) {
		blog(LOG_WARNING, "MP: Could not create media thread");
		return false;
	}

	c->thread_valid = true;
	return true;
}

bool mp_cache_init(mp_cache_t *c, const struct mp_media_info *info)
{
	struct mp_media_info info2 = *info;

	info2.opaque = c;
	info2.v_cb = fill_video;
	info2.a_cb = fill_audio;
	info2.v_preload_cb = NULL;
	info2.v_seek_cb = NULL;
	info2.stop_cb = NULL;
	info2.full_decode = true;

	mp_media_t *m = &c->m;

	pthread_mutex_init_value(&c->mutex);

	if (!mp_media_init(m, &info2)) {
		mp_cache_free(c);
		return false;
	}
	if (!mp_media_init2(m)) {
		mp_cache_free(c);
		return false;
	}

	c->opaque = info->opaque;
	c->v_cb = info->v_cb;
	c->a_cb = info->a_cb;
	c->stop_cb = info->stop_cb;
	c->ffmpeg_options = info->ffmpeg_options;
	c->v_seek_cb = info->v_seek_cb;
	c->v_preload_cb = info->v_preload_cb;
	c->request_preload = info->request_preload;
	c->speed = info->speed;
	c->media_duration = m->fmt->duration != AV_NOPTS_VALUE ? m->fmt->duration : 0;

	c->has_video = m->has_video;
	c->has_audio = m->has_audio;

	if (!base_sys_ts)
		base_sys_ts = (int64_t)os_gettime_ns();

	if (!mp_cache_init_internal(c, info)) {
		mp_cache_free(c);
		return false;
	}

	return true;
}

static void mp_kill_thread(mp_cache_t *c)
{
	if (c->thread_valid) {
		pthread_mutex_lock(&c->mutex);
		c->kill = true;
		pthread_mutex_unlock(&c->mutex);
		mp_cache_wake(c);

		pthread_join(c->thread, NULL);
	}
}

void mp_cache_free(mp_cache_t *c)
{
	if (!c)
		return;

	mp_cache_stop(c);
	mp_kill_thread(c);

	mp_media_free(&c->m);

	for (size_t i = 0; i < c->video_frames.num; i++) {
		struct obs_source_frame *f = &c->video_frames.array[i];
		obs_source_frame_free(f);
	}
	for (size_t i = 0; i < c->audio_segments.num; i++) {
		struct obs_source_audio *a = &c->audio_segments.array[i];
		bfree((void *)(uintptr_t)a->data[0]);
	}
	da_free(c->video_frames);
	da_free(c->audio_segments);

	bfree(c->path);
	bfree(c->format_name);
	pthread_mutex_destroy(&c->mutex);
	os_sem_destroy(c->sem);
	if (c->wake)
		os_event_destroy(c->wake);
	memset(c, 0, sizeof(*c));
}

void mp_cache_play(mp_cache_t *c, bool loop)
{
	pthread_mutex_lock(&c->mutex);

	if (c->active)
		c->reset = true;

	/* A stop the thread has not handled yet still resets the cache, but
	 * playback starts again, so it must not report that it stopped. */
	c->stopping = false;
	c->looping = loop;
	c->active = true;

	pthread_mutex_unlock(&c->mutex);

	mp_cache_wake(c);
}

void mp_cache_play_pause(mp_cache_t *c, bool pause)
{
	pthread_mutex_lock(&c->mutex);
	if (c->active) {
		c->pause = pause;
		c->reset_ts = !pause;
	}
	pthread_mutex_unlock(&c->mutex);

	mp_cache_wake(c);
}

void mp_cache_stop(mp_cache_t *c)
{
	pthread_mutex_lock(&c->mutex);
	if (c->active) {
		c->reset = true;
		c->active = false;
		c->stopping = true;
	}
	pthread_mutex_unlock(&c->mutex);

	mp_cache_wake(c);
}

void mp_cache_preload_frame(mp_cache_t *c)
{
	if (c->request_preload && c->thread_valid && c->v_preload_cb) {
		pthread_mutex_lock(&c->mutex);
		c->preload_frame = true;
		pthread_mutex_unlock(&c->mutex);
		mp_cache_wake(c);
	}
}

int64_t mp_cache_get_current_time(mp_cache_t *c)
{
	pthread_mutex_lock(&c->mutex);
	int64_t t = mp_cache_get_base_pts(c) * (int64_t)c->speed / 100000000LL;
	pthread_mutex_unlock(&c->mutex);
	return t;
}

void mp_cache_seek(mp_cache_t *c, int64_t pos)
{
	pthread_mutex_lock(&c->mutex);
	if (c->active) {
		c->seek = true;
		c->seek_pos = pos * 1000;
	}
	pthread_mutex_unlock(&c->mutex);

	mp_cache_wake(c);
}

int64_t mp_cache_get_frames(mp_cache_t *c)
{
	pthread_mutex_lock(&c->mutex);
	int64_t frames = (int64_t)c->video_frames.num;
	pthread_mutex_unlock(&c->mutex);
	return frames;
}

int64_t mp_cache_get_duration(mp_cache_t *c)
{
	pthread_mutex_lock(&c->mutex);
	int64_t duration = c->media_duration;
	pthread_mutex_unlock(&c->mutex);
	return duration;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef v_eof
#undef a_eof
