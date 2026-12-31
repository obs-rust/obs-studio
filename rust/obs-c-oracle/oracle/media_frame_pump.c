/* Test-only oracle: the original shared/media-playback/media-playback/frame-pump.c.h,
 * unmodified (build.rs copies it after its precompiled header), with its
 * exports renamed to oracle_* so it can link next to the Rust frame pump. It
 * calls nothing but the host table it is given. */
#define mp_frame_pump_prepare oracle_mp_frame_pump_prepare
#define mp_frame_pump_decode_all oracle_mp_frame_pump_decode_all
#define mp_frame_pump_decoded_end oracle_mp_frame_pump_decoded_end

/* Its precompiled header (build/media-playback-frame-pump.pch.h), with the
 * declarations renamed by the macros above. */
#include "shared/media-playback/media-playback/frame-pump.h"

#include "media-frame-pump-original.inc"

#include <stddef.h>

/* The layout of frame-pump.h's structs, for the test of the Rust mirrors:
 * the size, then the offset of each field in declaration order. */
#define MP_FRAME_PUMP_LAYOUT_LEN 43
void oracle_mp_frame_pump_layout(size_t out[MP_FRAME_PUMP_LAYOUT_LEN]);
void oracle_mp_frame_pump_layout(size_t out[MP_FRAME_PUMP_LAYOUT_LEN])
{
	size_t i = 0;

	out[i++] = sizeof(struct mp_frame_facts);
	out[i++] = offsetof(struct mp_frame_facts, has_video);
	out[i++] = offsetof(struct mp_frame_facts, has_audio);
	out[i++] = offsetof(struct mp_frame_facts, is_local_file);
	out[i++] = offsetof(struct mp_frame_facts, has_video_cb);
	out[i++] = sizeof(struct mp_frame_end);
	out[i++] = offsetof(struct mp_frame_end, present);
	out[i++] = offsetof(struct mp_frame_end, timestamp);
	out[i++] = offsetof(struct mp_frame_end, duration);
	out[i++] = sizeof(struct mp_frame_host);
	out[i++] = offsetof(struct mp_frame_host, opaque);
	out[i++] = offsetof(struct mp_frame_host, facts);
	out[i++] = offsetof(struct mp_frame_host, seeking_paused);
	out[i++] = offsetof(struct mp_frame_host, ready);
	out[i++] = offsetof(struct mp_frame_host, eof);
	out[i++] = offsetof(struct mp_frame_host, set_eof);
	out[i++] = offsetof(struct mp_frame_host, next_packet);
	out[i++] = offsetof(struct mp_frame_host, clear_frame);
	out[i++] = offsetof(struct mp_frame_host, video_ready);
	out[i++] = offsetof(struct mp_frame_host, clear_scaled);
	out[i++] = offsetof(struct mp_frame_host, decode_video);
	out[i++] = offsetof(struct mp_frame_host, decode_audio);
	out[i++] = offsetof(struct mp_frame_host, seek_exact);
	out[i++] = offsetof(struct mp_frame_host, drop_video);
	out[i++] = offsetof(struct mp_frame_host, drop_audio);
	out[i++] = offsetof(struct mp_frame_host, clear_seek_exact);
	out[i++] = offsetof(struct mp_frame_host, check_scaling);
	out[i++] = offsetof(struct mp_frame_host, scale_pending);
	out[i++] = offsetof(struct mp_frame_host, keyed);
	out[i++] = offsetof(struct mp_frame_host, scale);
	out[i++] = sizeof(struct mp_frame_decode_host);
	out[i++] = offsetof(struct mp_frame_decode_host, opaque);
	out[i++] = offsetof(struct mp_frame_decode_host, facts);
	out[i++] = offsetof(struct mp_frame_decode_host, begin);
	out[i++] = offsetof(struct mp_frame_decode_host, reset);
	out[i++] = offsetof(struct mp_frame_decode_host, eof);
	out[i++] = offsetof(struct mp_frame_decode_host, next_video);
	out[i++] = offsetof(struct mp_frame_decode_host, next_audio);
	out[i++] = offsetof(struct mp_frame_decode_host, prepare);
	out[i++] = offsetof(struct mp_frame_decode_host, last_video);
	out[i++] = offsetof(struct mp_frame_decode_host, last_audio);
	out[i++] = offsetof(struct mp_frame_decode_host, raise_duration);
	out[i++] = offsetof(struct mp_frame_decode_host, free);
}
