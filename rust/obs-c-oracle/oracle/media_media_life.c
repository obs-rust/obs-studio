/* Test-only oracle: the original shared/media-playback/media-playback/media-life.c.h,
 * unmodified (build.rs copies it after its precompiled header), with its
 * exports renamed to oracle_* so it can link next to the Rust public
 * lifecycle. It calls the host table it is given and the original C clock
 * (oracle/media_clock.c). */
#define mp_life_normalize oracle_mp_life_normalize
#define mp_life_init oracle_mp_life_init
#define mp_life_free oracle_mp_life_free
#define mp_life_command oracle_mp_life_command
#define mp_life_preload_frame oracle_mp_life_preload_frame
#define mp_life_current_time oracle_mp_life_current_time
#define mp_life_duration oracle_mp_life_duration
#define mp_life_frames oracle_mp_life_frames

#define mp_clock_position_ms oracle_mp_clock_position_ms
#define mp_clock_duration oracle_mp_clock_duration
#define mp_clock_frames oracle_mp_clock_frames

/* Its precompiled header (build/media-playback-media-life.pch.h), with the
 * declarations renamed by the macros above. */
#include "shared/media-playback/media-playback/clock.h"
#include "shared/media-playback/media-playback/media-life.h"

#include "media-media-life-original.inc"

#include <stddef.h>

/* The layout of media-life.h's structs, for the test of the Rust mirrors:
 * the size, then the offset of each field in declaration order. */
#define MP_MEDIA_LIFE_LAYOUT_LEN 65
void oracle_mp_media_life_layout(size_t out[MP_MEDIA_LIFE_LAYOUT_LEN]);
void oracle_mp_media_life_layout(size_t out[MP_MEDIA_LIFE_LAYOUT_LEN])
{
	size_t i = 0;

#define S(t) out[i++] = sizeof(struct t)
#define F(t, f) out[i++] = offsetof(struct t, f)
	S(mp_life_options);
	F(mp_life_options, is_local_file);
	F(mp_life_options, full_decode);
	F(mp_life_options, measure_duration);
	F(mp_life_options, speed);
	S(mp_life_settings);
	F(mp_life_settings, speed);
	F(mp_life_settings, measure_duration);
	S(mp_life_command);
	F(mp_life_command, kind);
	F(mp_life_command, looping);
	F(mp_life_command, reconnecting);
	F(mp_life_command, pause);
	F(mp_life_command, pos);
	S(mp_life_preload);
	F(mp_life_preload, request_preload);
	F(mp_life_preload, thread_valid);
	F(mp_life_preload, has_preload_cb);
	S(mp_life_position);
	F(mp_life_position, base_pts);
	F(mp_life_position, speed);
	F(mp_life_position, start_time);
	S(mp_life_facts);
	F(mp_life_facts, has_fmt);
	F(mp_life_facts, video_index);
	F(mp_life_facts, nb_frames);
	F(mp_life_facts, rate_num);
	F(mp_life_facts, rate_den);
	F(mp_life_facts, header_duration);
	F(mp_life_facts, measured_duration);
	F(mp_life_facts, measured_frames);
	S(mp_life_host);
	F(mp_life_host, opaque);
	F(mp_life_host, options);
	F(mp_life_host, prepare);
	F(mp_life_host, register_ffmpeg);
	F(mp_life_host, start_clock);
	F(mp_life_host, init_mutex);
	F(mp_life_host, init_sem);
	F(mp_life_host, init_wake);
	F(mp_life_host, log_failed);
	F(mp_life_host, copy_source);
	F(mp_life_host, create_thread);
	F(mp_life_host, set_thread_valid);
	F(mp_life_host, lock);
	F(mp_life_host, unlock);
	F(mp_life_host, wake);
	F(mp_life_host, control);
	F(mp_life_host, preload);
	F(mp_life_host, thread_valid);
	F(mp_life_host, join);
	F(mp_life_host, free_decoders);
	F(mp_life_host, free_packets);
	F(mp_life_host, close_input);
	F(mp_life_host, destroy_mutex);
	F(mp_life_host, destroy_sem);
	F(mp_life_host, has_wake);
	F(mp_life_host, destroy_wake);
	F(mp_life_host, free_scaler);
	F(mp_life_host, free_strings);
	F(mp_life_host, clear);
	F(mp_life_host, position);
	F(mp_life_host, facts);
	F(mp_life_host, log_no_video);
	F(mp_life_host, log_estimate);
#undef S
#undef F
}
