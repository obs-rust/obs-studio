/* Test-only oracle: the original shared/media-playback/media-playback/cursor.c.h,
 * unmodified (build.rs copies it after its precompiled header), with its
 * exports renamed to oracle_* so it can link next to the Rust cursor of the
 * preload cache. It calls the original clock (oracle/media_clock.c). */
#define mp_cache_cursor_seek oracle_mp_cache_cursor_seek
#define mp_cache_cursor_next_video oracle_mp_cache_cursor_next_video
#define mp_cache_cursor_video_sent oracle_mp_cache_cursor_video_sent
#define mp_cache_cursor_next_audio oracle_mp_cache_cursor_next_audio
#define mp_cache_cursor_audio_sent oracle_mp_cache_cursor_audio_sent
#define mp_cache_cursor_reset_ts oracle_mp_cache_cursor_reset_ts
#define mp_cache_cursor_begin_restart oracle_mp_cache_cursor_begin_restart
#define mp_cache_cursor_restart oracle_mp_cache_cursor_restart
#define mp_cache_cursor_advance oracle_mp_cache_cursor_advance
#define mp_cache_cursor_ended oracle_mp_cache_cursor_ended
#define mp_cache_cursor_reach_end oracle_mp_cache_cursor_reach_end
#define mp_cache_cursor_hold oracle_mp_cache_cursor_hold

#define mp_clock_can_play oracle_mp_clock_can_play
#define mp_clock_frame_ts oracle_mp_clock_frame_ts
#define mp_clock_min_pts oracle_mp_clock_min_pts
#define mp_clock_base_pts oracle_mp_clock_base_pts
#define mp_clock_advance oracle_mp_clock_advance
#define mp_clock_wait oracle_mp_clock_wait
#define mp_clock_hold oracle_mp_clock_hold
#define mp_clock_loop_base oracle_mp_clock_loop_base
#define mp_clock_shift oracle_mp_clock_shift
#define mp_clock_position_ms oracle_mp_clock_position_ms
#define mp_clock_seek_ns oracle_mp_clock_seek_ns
#define mp_clock_seek oracle_mp_clock_seek
#define mp_clock_next_ts oracle_mp_clock_next_ts
#define mp_clock_cache_ts oracle_mp_clock_cache_ts
#define mp_clock_duration oracle_mp_clock_duration
#define mp_clock_frames oracle_mp_clock_frames
#define mp_clock_ready oracle_mp_clock_ready
#define mp_clock_ended oracle_mp_clock_ended
#define mp_clock_before_seek_target oracle_mp_clock_before_seek_target
#define mp_clock_preload_target oracle_mp_clock_preload_target
#define mp_clock_packet_ts oracle_mp_clock_packet_ts
#define mp_clock_packet_end oracle_mp_clock_packet_end
#define mp_clock_measured_end oracle_mp_clock_measured_end
#define mp_clock_measured_duration oracle_mp_clock_measured_duration

/* Its precompiled header (build/media-playback-cursor.pch.h), with the
 * declarations renamed by the macros above. */
#include "shared/media-playback/media-playback/cursor.h"
#include "shared/media-playback/media-playback/clock.h"

#include "media-cursor-original.inc"

#include <stddef.h>

/* The layout of cursor.h's structs, for the test of the Rust mirrors: the
 * size, then the offset of each field in declaration order. */
#define MP_CURSOR_LAYOUT_LEN 31
void oracle_mp_cache_cursor_layout(size_t out[MP_CURSOR_LAYOUT_LEN]);
void oracle_mp_cache_cursor_layout(size_t out[MP_CURSOR_LAYOUT_LEN])
{
	size_t i = 0;

	out[i++] = sizeof(struct mp_cache_cursor);
	out[i++] = offsetof(struct mp_cache_cursor, cur_v_idx);
	out[i++] = offsetof(struct mp_cache_cursor, cur_a_idx);
	out[i++] = offsetof(struct mp_cache_cursor, next_v_idx);
	out[i++] = offsetof(struct mp_cache_cursor, next_a_idx);
	out[i++] = offsetof(struct mp_cache_cursor, next_v_ts);
	out[i++] = offsetof(struct mp_cache_cursor, next_a_ts);
	out[i++] = offsetof(struct mp_cache_cursor, final_v_duration);
	out[i++] = offsetof(struct mp_cache_cursor, final_a_duration);
	out[i++] = offsetof(struct mp_cache_cursor, last_frame_held);
	out[i++] = offsetof(struct mp_cache_cursor, play_sys_ts);
	out[i++] = offsetof(struct mp_cache_cursor, next_pts_ns);
	out[i++] = offsetof(struct mp_cache_cursor, next_ns);
	out[i++] = offsetof(struct mp_cache_cursor, start_ts);
	out[i++] = offsetof(struct mp_cache_cursor, base_ts);
	out[i++] = offsetof(struct mp_cache_cursor, seek_next_ts);
	out[i++] = offsetof(struct mp_cache_cursor, eof);
	out[i++] = sizeof(struct mp_cache_frames);
	out[i++] = offsetof(struct mp_cache_frames, has_video);
	out[i++] = offsetof(struct mp_cache_frames, v_timestamps);
	out[i++] = offsetof(struct mp_cache_frames, v_stride);
	out[i++] = offsetof(struct mp_cache_frames, v_count);
	out[i++] = offsetof(struct mp_cache_frames, has_audio);
	out[i++] = offsetof(struct mp_cache_frames, a_timestamps);
	out[i++] = offsetof(struct mp_cache_frames, a_stride);
	out[i++] = offsetof(struct mp_cache_frames, a_count);
	out[i++] = sizeof(enum mp_cache_send);
	out[i++] = sizeof(struct mp_cache_next);
	out[i++] = offsetof(struct mp_cache_next, send);
	out[i++] = offsetof(struct mp_cache_next, index);
	out[i++] = offsetof(struct mp_cache_next, timestamp);
}
