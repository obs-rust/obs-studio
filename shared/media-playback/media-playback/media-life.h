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

/* The public lifecycle of the media (media.c), #7691 step 6b: the options
 * mp_media_init() normalises, the order in which it sets the media up and
 * starts its thread, the order in which mp_media_free() stops the thread
 * and releases the media, the requests of mp_media_play(),
 * mp_media_play_pause(), mp_media_preload_frame(), mp_media_stop() and
 * mp_media_seek(), and the getters mp_media_get_current_time(),
 * mp_media_get_duration() and mp_media_get_frames(). They call the media
 * only through struct mp_life_host: pthread, os_sem, os_event, the copies
 * and frees, the FFmpeg frees, the requests to the media thread, the log and
 * the FFmpeg registration stay in media.c. The hybrid build links the Rust
 * port (rust/obs-media-playback); the C backend compiles media-life.c. */

#pragma once

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* What mp_life_normalize() reads of struct mp_media_info. */
struct mp_life_options {
	bool is_local_file;
	bool full_decode;
	bool measure_duration;
	int speed;
};

/* What the media keeps of them. */
struct mp_life_settings {
	/* in percent; 100 outside a local file or outside 1..200 */
	int speed;
	/* only for a local file that is not decoded whole (the cache measures
	 * what it decodes) */
	bool measure_duration;
};

/* The step of mp_life_init() that failed, as log_failed() reports it. */
#define MP_LIFE_NO_MUTEX 0
#define MP_LIFE_NO_SEMAPHORE 1
#define MP_LIFE_NO_WAKE 2
#define MP_LIFE_NO_THREAD 3

/* A request to the media thread, as control() makes it. */
#define MP_LIFE_PLAY 0
#define MP_LIFE_PLAY_PAUSE 1
#define MP_LIFE_PRELOAD 2
#define MP_LIFE_STOP 3
#define MP_LIFE_SEEK 4
#define MP_LIFE_KILL 5

struct mp_life_command {
	/* MP_LIFE_PLAY .. MP_LIFE_KILL */
	int kind;
	/* MP_LIFE_PLAY */
	bool looping;
	bool reconnecting;
	/* MP_LIFE_PLAY_PAUSE */
	bool pause;
	/* MP_LIFE_SEEK, in milliseconds */
	int64_t pos;
};

/* The three gates of mp_media_preload_frame(). */
struct mp_life_preload {
	bool request_preload;
	bool thread_valid;
	bool has_preload_cb;
};

/* What mp_media_get_current_time() reads under the mutex. */
struct mp_life_position {
	int64_t base_pts;
	int speed;
	int64_t start_time;
};

/* What the duration and frame getters read under the mutex. */
struct mp_life_facts {
	/* the format context is published */
	bool has_fmt;
	/* the header's video stream, < 0 without one */
	int video_index;
	int64_t nb_frames;
	int rate_num;
	int rate_den;
	int64_t header_duration;
	int64_t measured_duration;
	int64_t measured_frames;
};

struct mp_life_host {
	void *opaque;

	/* mp_life_init() */
	struct mp_life_options (*options)(void *opaque);
	/* Clears the media, keeps the callbacks and the options of the info, the
	 * settings, and initialises the packet pool. */
	void (*prepare)(void *opaque, struct mp_life_settings settings);
	/* avdevice_register_all() and avformat_network_init(), once. */
	void (*register_ffmpeg)(void *opaque);
	/* Sets the clock base of every media, once. */
	void (*start_clock)(void *opaque);
	/* pthread_mutex_init(), os_sem_init() and os_event_init(); false when
	 * they failed. */
	bool (*init_mutex)(void *opaque);
	bool (*init_sem)(void *opaque);
	bool (*init_wake)(void *opaque);
	/* The warning for MP_LIFE_NO_MUTEX .. MP_LIFE_NO_THREAD. */
	void (*log_failed)(void *opaque, int failure);
	/* Copies the path and the format name and keeps the hardware decoding
	 * choice. */
	void (*copy_source)(void *opaque);
	/* pthread_create() of the media thread; false when it failed. */
	bool (*create_thread)(void *opaque);
	void (*set_thread_valid)(void *opaque);

	/* the requests */
	void (*lock)(void *opaque);
	void (*unlock)(void *opaque);
	/* Wakes the media thread. */
	void (*wake)(void *opaque);
	/* The mp_control_*() of the request, with the mutex held. */
	void (*control)(void *opaque, struct mp_life_command command);
	struct mp_life_preload (*preload)(void *opaque);

	/* mp_life_free() */
	bool (*thread_valid)(void *opaque);
	/* pthread_join() of the media thread. */
	void (*join)(void *opaque);
	/* mp_decode_free() of both decoders. */
	void (*free_decoders)(void *opaque);
	/* Frees the packets of the pool and the pool. */
	void (*free_packets)(void *opaque);
	/* avformat_close_input(). */
	void (*close_input)(void *opaque);
	void (*destroy_mutex)(void *opaque);
	void (*destroy_sem)(void *opaque);
	bool (*has_wake)(void *opaque);
	void (*destroy_wake)(void *opaque);
	/* Frees the scaler and its picture. */
	void (*free_scaler)(void *opaque);
	/* Frees the path, the format name and the FFmpeg options. */
	void (*free_strings)(void *opaque);
	/* Clears the media, as mp_media_init() found it. */
	void (*clear)(void *opaque);

	/* the getters, with the mutex held */
	struct mp_life_position (*position)(void *opaque);
	struct mp_life_facts (*facts)(void *opaque);
	void (*log_no_video)(void *opaque);
	void (*log_estimate)(void *opaque);
};

/* mp_media_init()'s option rules. */
struct mp_life_settings mp_life_normalize(struct mp_life_options options);

/* mp_media_init(): sets the media up and starts its thread (none for a
 * full decode); on a failure releases it again (mp_life_free()) and gives
 * false. */
bool mp_life_init(const struct mp_life_host *host);

/* mp_media_free(): stops and ends the media thread, then releases the
 * media. */
void mp_life_free(const struct mp_life_host *host);

/* mp_media_play(), mp_media_play_pause(), mp_media_stop() and
 * mp_media_seek(): the request under the mutex, then the wake. */
void mp_life_command(const struct mp_life_host *host, struct mp_life_command command);

/* mp_media_preload_frame(): the request only with a preload request, a
 * thread and a preload callback. */
void mp_life_preload_frame(const struct mp_life_host *host);

/* mp_media_get_current_time(), in milliseconds of the media. */
int64_t mp_life_current_time(const struct mp_life_host *host);

/* mp_media_get_duration(): 0 before the media is open. */
int64_t mp_life_duration(const struct mp_life_host *host);

/* mp_media_get_frames(): 0 before the media is open or without a video
 * stream. */
int64_t mp_life_frames(const struct mp_life_host *host);

#ifdef __cplusplus
}
#endif
