/* Test-only oracle: the original shared/media-playback/media-playback/media-thread.c.h,
 * unmodified (build.rs copies it after its precompiled header), with its
 * exports renamed to oracle_* so it can link next to the Rust loop of the
 * media thread. It calls nothing but the host table it is given. */
#define mp_media_thread_run oracle_mp_media_thread_run
#define mp_media_thread_reset oracle_mp_media_thread_reset
#define mp_media_thread_eof oracle_mp_media_thread_eof

/* Its precompiled header (build/media-playback-media-thread.pch.h), with the
 * declarations renamed by the macros above. */
#include "shared/media-playback/media-playback/media-thread.h"

#include "media-media-thread-original.inc"

#include <stddef.h>

/* The layout of media-thread.h's structs, for the test of the Rust mirrors:
 * the size, then the offset of each field in declaration order. */
#define MP_MEDIA_THREAD_LAYOUT_LEN 39
void oracle_mp_media_thread_layout(size_t out[MP_MEDIA_THREAD_LAYOUT_LEN]);
void oracle_mp_media_thread_layout(size_t out[MP_MEDIA_THREAD_LAYOUT_LEN])
{
	size_t i = 0;

	out[i++] = sizeof(struct mp_media_facts);
	out[i++] = offsetof(struct mp_media_facts, has_video);
	out[i++] = offsetof(struct mp_media_facts, has_audio);
	out[i++] = offsetof(struct mp_media_facts, is_local_file);
	out[i++] = offsetof(struct mp_media_facts, has_preload_cb);
	out[i++] = offsetof(struct mp_media_facts, has_stop_cb);
	out[i++] = offsetof(struct mp_media_facts, start_time);
	out[i++] = sizeof(struct mp_media_state);
	out[i++] = offsetof(struct mp_media_state, active);
	out[i++] = offsetof(struct mp_media_state, pause);
	out[i++] = sizeof(struct mp_media_host);
	out[i++] = offsetof(struct mp_media_host, opaque);
	out[i++] = offsetof(struct mp_media_host, facts);
	out[i++] = offsetof(struct mp_media_host, state);
	out[i++] = offsetof(struct mp_media_host, wait);
	out[i++] = offsetof(struct mp_media_host, sleep);
	out[i++] = offsetof(struct mp_media_host, take);
	out[i++] = offsetof(struct mp_media_host, reset_ts);
	out[i++] = offsetof(struct mp_media_host, seek_to);
	out[i++] = offsetof(struct mp_media_host, seek_next_ts);
	out[i++] = offsetof(struct mp_media_host, due_now);
	out[i++] = offsetof(struct mp_media_host, preload_ready);
	out[i++] = offsetof(struct mp_media_host, send_preload_frame);
	out[i++] = offsetof(struct mp_media_host, next_video);
	out[i++] = offsetof(struct mp_media_host, next_audio);
	out[i++] = offsetof(struct mp_media_host, prepare);
	out[i++] = offsetof(struct mp_media_host, ended);
	out[i++] = offsetof(struct mp_media_host, held);
	out[i++] = offsetof(struct mp_media_host, set_held);
	out[i++] = offsetof(struct mp_media_host, looping);
	out[i++] = offsetof(struct mp_media_host, hold);
	out[i++] = offsetof(struct mp_media_host, end);
	out[i++] = offsetof(struct mp_media_host, begin_reset);
	out[i++] = offsetof(struct mp_media_host, take_reset);
	out[i++] = offsetof(struct mp_media_host, restart_clock);
	out[i++] = offsetof(struct mp_media_host, clear_pause);
	out[i++] = offsetof(struct mp_media_host, stop_superseded);
	out[i++] = offsetof(struct mp_media_host, report_stop);
	out[i++] = offsetof(struct mp_media_host, advance);
}
