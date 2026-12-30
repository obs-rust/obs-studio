/* Test-only oracle: the original shared/media-playback/media-playback/clock.c.h,
 * unmodified (build.rs copies it after its precompiled header), with its
 * exports renamed to oracle_* so it can link next to the Rust clock. */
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

/* Its precompiled header (build/media-playback-clock.pch.h), with the
 * declarations renamed by the macros above. */
#include "shared/media-playback/media-playback/clock.h"

#include <assert.h>
#include <math.h>

#include "media-clock-original.inc"
