/* Test-only oracle: the original shared/media-playback/media-playback/cache-life.c.h,
 * unmodified (build.rs copies it after its precompiled header), with its
 * exports renamed to oracle_* so it can link next to the Rust public
 * lifecycle and send glue of the preload cache. It calls nothing but the
 * host table it is given. */
#define mp_cache_life_init oracle_mp_cache_life_init
#define mp_cache_life_free oracle_mp_cache_life_free
#define mp_cache_life_command oracle_mp_cache_life_command
#define mp_cache_life_preload_frame oracle_mp_cache_life_preload_frame
#define mp_cache_life_current_time oracle_mp_cache_life_current_time
#define mp_cache_life_frames oracle_mp_cache_life_frames
#define mp_cache_life_duration oracle_mp_cache_life_duration
#define mp_cache_life_send_video oracle_mp_cache_life_send_video
#define mp_cache_life_send_audio oracle_mp_cache_life_send_audio
#define mp_cache_life_seek_to oracle_mp_cache_life_seek_to
#define mp_cache_life_audio_layout oracle_mp_cache_life_audio_layout

/* Its precompiled header (build/media-playback-cache-life.pch.h), with the
 * declarations renamed by the macros above. */
#include "shared/media-playback/media-playback/clock.h"
#include "shared/media-playback/media-playback/cache-life.h"

#include "media-cache-life-original.inc"

#include <stddef.h>

/* The layout of cache-life.h's structs, for the test of the Rust mirrors:
 * the size, then the offset of each field in declaration order. */
#define MP_CACHE_LIFE_LAYOUT_LEN 65
void oracle_mp_cache_life_layout(size_t out[MP_CACHE_LIFE_LAYOUT_LEN]);
void oracle_mp_cache_life_layout(size_t out[MP_CACHE_LIFE_LAYOUT_LEN])
{
	size_t i = 0;

#define S(t) out[i++] = sizeof(struct t)
#define F(t, f) out[i++] = offsetof(struct t, f)
	S(mp_cache_inner);
	F(mp_cache_inner, fill_callbacks);
	F(mp_cache_inner, keep_preload_cb);
	F(mp_cache_inner, keep_seek_cb);
	F(mp_cache_inner, keep_stop_cb);
	F(mp_cache_inner, full_decode);
	S(mp_cache_media);
	F(mp_cache_media, duration);
	F(mp_cache_media, has_video);
	F(mp_cache_media, has_audio);
	S(mp_cache_position);
	F(mp_cache_position, base_pts);
	F(mp_cache_position, speed);
	S(mp_cache_audio_layout);
	F(mp_cache_audio_layout, planes);
	F(mp_cache_audio_layout, offset);
	F(mp_cache_audio_layout, size);
	S(mp_cache_life_host);
	F(mp_cache_life_host, opaque);
	F(mp_cache_life_host, init_mutex_value);
	F(mp_cache_life_host, init_media);
	F(mp_cache_life_host, open_media);
	F(mp_cache_life_host, keep_callbacks);
	F(mp_cache_life_host, media);
	F(mp_cache_life_host, keep_media);
	F(mp_cache_life_host, start_clock);
	F(mp_cache_life_host, init_mutex);
	F(mp_cache_life_host, init_sem);
	F(mp_cache_life_host, init_wake);
	F(mp_cache_life_host, log_failed);
	F(mp_cache_life_host, copy_source);
	F(mp_cache_life_host, create_thread);
	F(mp_cache_life_host, set_thread_valid);
	F(mp_cache_life_host, lock);
	F(mp_cache_life_host, unlock);
	F(mp_cache_life_host, wake);
	F(mp_cache_life_host, control);
	F(mp_cache_life_host, preload);
	F(mp_cache_life_host, thread_valid);
	F(mp_cache_life_host, join);
	F(mp_cache_life_host, free_media);
	F(mp_cache_life_host, video_count);
	F(mp_cache_life_host, free_video_frame);
	F(mp_cache_life_host, audio_count);
	F(mp_cache_life_host, free_audio_segment);
	F(mp_cache_life_host, free_arrays);
	F(mp_cache_life_host, free_strings);
	F(mp_cache_life_host, destroy_mutex);
	F(mp_cache_life_host, destroy_sem);
	F(mp_cache_life_host, has_wake);
	F(mp_cache_life_host, destroy_wake);
	F(mp_cache_life_host, clear);
	F(mp_cache_life_host, position);
	F(mp_cache_life_host, frames);
	F(mp_cache_life_host, duration);
	F(mp_cache_life_host, next_video);
	F(mp_cache_life_host, next_audio);
	F(mp_cache_life_host, has_video_cb);
	F(mp_cache_life_host, has_audio_cb);
	F(mp_cache_life_host, send_video);
	F(mp_cache_life_host, send_audio);
	F(mp_cache_life_host, video_sent);
	F(mp_cache_life_host, audio_sent);
	F(mp_cache_life_host, seek);
	F(mp_cache_life_host, log_invalid_seek);
#undef S
#undef F
}
