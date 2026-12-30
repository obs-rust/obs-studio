/* Test-only oracle: the original shared/media-playback/media-playback/cache-thread.c.h,
 * unmodified (build.rs copies it after its precompiled header), with its
 * export renamed to oracle_* so it can link next to the Rust loop of the
 * preload cache's thread. It calls nothing but the host table it is given. */
#define mp_cache_thread_run oracle_mp_cache_thread_run

/* Its precompiled header (build/media-playback-cache-thread.pch.h), with the
 * declaration renamed by the macro above. */
#include "shared/media-playback/media-playback/cache-thread.h"

#include "media-cache-thread-original.inc"

#include <stddef.h>

/* The layout of cache-thread.h's structs, for the test of the Rust mirrors:
 * the size, then the offset of each field in declaration order. */
#define MP_CACHE_THREAD_LAYOUT_LEN 36
void oracle_mp_cache_thread_layout(size_t out[MP_CACHE_THREAD_LAYOUT_LEN]);
void oracle_mp_cache_thread_layout(size_t out[MP_CACHE_THREAD_LAYOUT_LEN])
{
	size_t i = 0;

	out[i++] = sizeof(struct mp_cache_facts);
	out[i++] = offsetof(struct mp_cache_facts, has_video);
	out[i++] = offsetof(struct mp_cache_facts, has_audio);
	out[i++] = offsetof(struct mp_cache_facts, has_video_frames);
	out[i++] = offsetof(struct mp_cache_facts, has_seek_cb);
	out[i++] = offsetof(struct mp_cache_facts, has_preload_cb);
	out[i++] = offsetof(struct mp_cache_facts, has_stop_cb);
	out[i++] = sizeof(struct mp_cache_state);
	out[i++] = offsetof(struct mp_cache_state, active);
	out[i++] = offsetof(struct mp_cache_state, pause);
	out[i++] = sizeof(struct mp_cache_host);
	out[i++] = offsetof(struct mp_cache_host, opaque);
	out[i++] = offsetof(struct mp_cache_host, decode);
	out[i++] = offsetof(struct mp_cache_host, facts);
	out[i++] = offsetof(struct mp_cache_host, state);
	out[i++] = offsetof(struct mp_cache_host, wait);
	out[i++] = offsetof(struct mp_cache_host, sleep);
	out[i++] = offsetof(struct mp_cache_host, take);
	out[i++] = offsetof(struct mp_cache_host, reset_ts);
	out[i++] = offsetof(struct mp_cache_host, seek_to);
	out[i++] = offsetof(struct mp_cache_host, seek_next_ts);
	out[i++] = offsetof(struct mp_cache_host, due_now);
	out[i++] = offsetof(struct mp_cache_host, next_video);
	out[i++] = offsetof(struct mp_cache_host, next_audio);
	out[i++] = offsetof(struct mp_cache_host, send_preload_frame);
	out[i++] = offsetof(struct mp_cache_host, reach_end);
	out[i++] = offsetof(struct mp_cache_host, looping);
	out[i++] = offsetof(struct mp_cache_host, hold);
	out[i++] = offsetof(struct mp_cache_host, ended);
	out[i++] = offsetof(struct mp_cache_host, end);
	out[i++] = offsetof(struct mp_cache_host, begin_restart);
	out[i++] = offsetof(struct mp_cache_host, restart);
	out[i++] = offsetof(struct mp_cache_host, clear_pause);
	out[i++] = offsetof(struct mp_cache_host, stop_superseded);
	out[i++] = offsetof(struct mp_cache_host, report_stop);
	out[i++] = offsetof(struct mp_cache_host, advance);
}
