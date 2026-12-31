/* Test-only oracle: the original shared/media-playback/media-playback/frame-build.c.h,
 * unmodified (build.rs copies it after its precompiled header), with its
 * exports renamed to oracle_* so it can link next to the Rust frame build.
 * It calls the host table it is given and the original C playback clock and
 * frame description (oracle/media_clock.c, oracle/media_frame_format.c). */
#define mp_frame_build_audio oracle_mp_frame_build_audio
#define mp_frame_build_video oracle_mp_frame_build_video
#define mp_frame_build_planes oracle_mp_frame_build_planes

#define mp_clock_can_play oracle_mp_clock_can_play
#define mp_clock_frame_ts oracle_mp_clock_frame_ts
#define mp_clock_preload_target oracle_mp_clock_preload_target
#define mp_format_video oracle_mp_format_video
#define mp_format_audio oracle_mp_format_audio
#define mp_format_speakers oracle_mp_format_speakers
#define mp_format_color_space oracle_mp_format_color_space
#define mp_format_color_range oracle_mp_format_color_range
#define mp_format_trc oracle_mp_format_trc
#define mp_format_flipped oracle_mp_format_flipped
#define mp_format_audio_rate oracle_mp_format_audio_rate

/* Its precompiled header (build/media-playback-frame-build.pch.h), with the
 * declarations renamed by the macros above. */
#include <stdlib.h>

#include "shared/media-playback/media-playback/clock.h"
#include "shared/media-playback/media-playback/frame-format.h"
#include "shared/media-playback/media-playback/frame-build.h"

#include "media-frame-build-original.inc"

#include <stddef.h>

/* The layout of frame-build.h's structs, for the test of the Rust mirrors:
 * the size, then the offset of each field in declaration order. */
#define MP_FRAME_BUILD_LAYOUT_LEN 93
void oracle_mp_frame_build_layout(size_t out[MP_FRAME_BUILD_LAYOUT_LEN]);
void oracle_mp_frame_build_layout(size_t out[MP_FRAME_BUILD_LAYOUT_LEN])
{
	size_t i = 0;

#define S(t) out[i++] = sizeof(struct t)
#define F(t, f) out[i++] = offsetof(struct t, f)
	S(mp_build_clock);
	F(mp_build_clock, full_decode);
	F(mp_build_clock, next_pts_ns);
	F(mp_build_clock, base_ts);
	F(mp_build_clock, start_ts);
	F(mp_build_clock, play_sys_ts);
	F(mp_build_clock, base_sys_ts);
	S(mp_build_src_planes);
	F(mp_build_src_planes, data);
	F(mp_build_src_planes, linesize);
	S(mp_build_planes);
	F(mp_build_planes, data);
	F(mp_build_planes, linesize);
	F(mp_build_planes, flip);
	S(mp_build_audio_facts);
	F(mp_build_audio_facts, clock);
	F(mp_build_audio_facts, frame_ready);
	F(mp_build_audio_facts, frame_pts);
	F(mp_build_audio_facts, has_cb);
	F(mp_build_audio_facts, speed);
	S(mp_build_audio_frame);
	F(mp_build_audio_frame, data);
	F(mp_build_audio_frame, sample_rate);
	F(mp_build_audio_frame, channels);
	F(mp_build_audio_frame, format);
	F(mp_build_audio_frame, nb_samples);
	S(mp_build_audio);
	F(mp_build_audio, data);
	F(mp_build_audio, frames);
	F(mp_build_audio, speakers);
	F(mp_build_audio, format);
	F(mp_build_audio, samples_per_sec);
	F(mp_build_audio, timestamp);
	S(mp_build_audio_host);
	F(mp_build_audio_host, opaque);
	F(mp_build_audio_host, facts);
	F(mp_build_audio_host, clear_ready);
	F(mp_build_audio_host, frame);
	F(mp_build_audio_host, send);
	S(mp_build_video_facts);
	F(mp_build_video_facts, clock);
	F(mp_build_video_facts, frame_ready);
	F(mp_build_video_facts, frame_pts);
	F(mp_build_video_facts, output_pts);
	F(mp_build_video_facts, has_cb);
	F(mp_build_video_facts, has_seek_cb);
	F(mp_build_video_facts, request_preload);
	F(mp_build_video_facts, seek_next_ts);
	F(mp_build_video_facts, has_scaler);
	F(mp_build_video_facts, is_local_file);
	F(mp_build_video_facts, is_linear_alpha);
	F(mp_build_video_facts, got_first_keyframe);
	F(mp_build_video_facts, force_range);
	F(mp_build_video_facts, scale_format);
	F(mp_build_video_facts, cur_format);
	F(mp_build_video_facts, cur_space);
	F(mp_build_video_facts, cur_range);
	F(mp_build_video_facts, max_luminance);
	S(mp_build_video_frame);
	F(mp_build_video_frame, planes);
	F(mp_build_video_frame, width);
	F(mp_build_video_frame, height);
	F(mp_build_video_frame, colorspace);
	F(mp_build_video_frame, color_trc);
	F(mp_build_video_frame, color_primaries);
	F(mp_build_video_frame, color_range);
	S(mp_build_fields);
	F(mp_build_fields, timestamp);
	F(mp_build_fields, width);
	F(mp_build_fields, height);
	F(mp_build_fields, max_luminance);
	F(mp_build_fields, flip);
	F(mp_build_fields, linear_alpha);
	F(mp_build_fields, trc);
	S(mp_build_video_host);
	F(mp_build_video_host, opaque);
	F(mp_build_video_host, facts);
	F(mp_build_video_host, clear_ready);
	F(mp_build_video_host, frame);
	F(mp_build_video_host, set_output);
	F(mp_build_video_host, clear_scaled);
	F(mp_build_video_host, log_zero_size);
	F(mp_build_video_host, scale);
	F(mp_build_video_host, scaled);
	F(mp_build_video_host, set_planes);
	F(mp_build_video_host, set_color);
	F(mp_build_video_host, clear_format);
	F(mp_build_video_host, set_fields);
	F(mp_build_video_host, is_keyframe);
	F(mp_build_video_host, set_keyed);
	F(mp_build_video_host, send);
	out[i++] = sizeof(enum mp_build_target);
	out[i++] = sizeof(enum video_format);
#undef S
#undef F
}

/* mp_frame_build_planes() through a pointer, so the oracle crate needs no
 * mirror of struct mp_build_planes. */
void oracle_mp_frame_build_planes_into(const struct mp_build_src_planes *src, size_t count, int height,
				       struct mp_build_planes *out);
void oracle_mp_frame_build_planes_into(const struct mp_build_src_planes *src, size_t count, int height,
				       struct mp_build_planes *out)
{
	*out = oracle_mp_frame_build_planes(src, count, height);
}
