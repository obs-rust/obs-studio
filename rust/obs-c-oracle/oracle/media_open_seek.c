/* Test-only oracle: the original shared/media-playback/media-playback/open-seek.c.h,
 * unmodified (build.rs copies it after its precompiled header), with its
 * exports renamed to oracle_* so it can link next to the Rust open and seek.
 * It calls the host table it is given and the original C seek plan
 * (oracle/media_open_options.c). */
#define mp_open_seek_open oracle_mp_open_seek_open
#define mp_open_seek_seek oracle_mp_open_seek_seek

#define mp_open_options oracle_mp_open_options
#define mp_open_is_rtsp oracle_mp_open_is_rtsp
#define mp_seek_plan oracle_mp_seek_plan

/* Its precompiled header (build/media-playback-open-seek.pch.h), with the
 * declarations renamed by the macros above. */
#include "shared/media-playback/media-playback/open-options.h"
#include "shared/media-playback/media-playback/open-seek.h"

#include "media-open-seek-original.inc"

#include <stddef.h>

/* The layout of open-seek.h's structs, for the test of the Rust mirrors:
 * the size, then the offset of each field in declaration order. */
#define MP_OPEN_SEEK_LAYOUT_LEN 48
void oracle_mp_open_seek_layout(size_t out[MP_OPEN_SEEK_LAYOUT_LEN]);
void oracle_mp_open_seek_layout(size_t out[MP_OPEN_SEEK_LAYOUT_LEN])
{
	size_t i = 0;

#define S(t) out[i++] = sizeof(struct t)
#define F(t, f) out[i++] = offsetof(struct t, f)
	S(mp_open_facts);
	F(mp_open_facts, has_format_name);
	F(mp_open_facts, has_ffmpeg_options);
	F(mp_open_facts, measure_duration);
	F(mp_open_facts, options);
	S(mp_open_host);
	F(mp_open_host, opaque);
	F(mp_open_host, facts);
	F(mp_open_host, find_format);
	F(mp_open_host, log_no_format);
	F(mp_open_host, set_buffer_size);
	F(mp_open_host, parse_options);
	F(mp_open_host, log_bad_options);
	F(mp_open_host, alloc_context);
	F(mp_open_host, set_no_buffer);
	F(mp_open_host, set_live_probe);
	F(mp_open_host, set_network);
	F(mp_open_host, open_input);
	F(mp_open_host, reconnecting);
	F(mp_open_host, log_open_failed);
	F(mp_open_host, find_stream_info);
	F(mp_open_host, log_no_stream_info);
	F(mp_open_host, close_input);
	F(mp_open_host, publish);
	F(mp_open_host, init_video);
	F(mp_open_host, init_audio);
	F(mp_open_host, log_no_streams);
	F(mp_open_host, measure_duration);
	S(mp_seek_facts);
	F(mp_seek_facts, has_duration);
	F(mp_seek_facts, is_local_file);
	F(mp_seek_facts, has_video);
	F(mp_seek_facts, has_audio);
	F(mp_seek_facts, seek_next_ts);
	F(mp_seek_facts, paused);
	F(mp_seek_facts, has_preload_cb);
	S(mp_seek_host);
	F(mp_seek_host, opaque);
	F(mp_seek_host, facts);
	F(mp_seek_host, seek_frame);
	F(mp_seek_host, log_seek_failed);
	F(mp_seek_host, clear_eof);
	F(mp_seek_host, set_target);
	F(mp_seek_host, flush_video);
	F(mp_seek_host, clear_scaled);
	F(mp_seek_host, prepare);
	F(mp_seek_host, preload);
	F(mp_seek_host, flush_audio);
#undef S
#undef F
}
