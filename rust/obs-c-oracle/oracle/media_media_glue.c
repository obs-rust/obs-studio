/* Test-only oracle: the original shared/media-playback/media-playback/media-glue.c.h,
 * unmodified (build.rs copies it after its precompiled header), with its
 * exports renamed to oracle_* so it can link next to the Rust FFmpeg glue.
 * It calls the host table it is given and the original C clock and scaler
 * decision (oracle/media_clock.c, oracle/media_frame_format.c). */
#define mp_glue_next_packet oracle_mp_glue_next_packet
#define mp_glue_check_scaling oracle_mp_glue_check_scaling
#define mp_glue_measure_duration oracle_mp_glue_measure_duration
#define mp_glue_interrupt oracle_mp_glue_interrupt

#define mp_clock_packet_ts oracle_mp_clock_packet_ts
#define mp_clock_packet_end oracle_mp_clock_packet_end
#define mp_clock_measured_end oracle_mp_clock_measured_end
#define mp_clock_measured_duration oracle_mp_clock_measured_duration
#define mp_format_scale oracle_mp_format_scale

/* Its precompiled header (build/media-playback-media-glue.pch.h), with the
 * declarations renamed by the macros above. */
#include "shared/media-playback/media-playback/clock.h"
#include "shared/media-playback/media-playback/frame-format.h"
#include "shared/media-playback/media-playback/media-glue.h"

#include "media-media-glue-original.inc"

#include <stddef.h>

/* The layout of media-glue.h's structs, for the test of the Rust mirrors:
 * the size, then the offset of each field in declaration order. */
#define MP_MEDIA_GLUE_LAYOUT_LEN 67
void oracle_mp_media_glue_layout(size_t out[MP_MEDIA_GLUE_LAYOUT_LEN]);
void oracle_mp_media_glue_layout(size_t out[MP_MEDIA_GLUE_LAYOUT_LEN])
{
	size_t i = 0;

#define S(t) out[i++] = sizeof(struct t)
#define F(t, f) out[i++] = offsetof(struct t, f)
	S(mp_packet_streams);
	F(mp_packet_streams, has_audio);
	F(mp_packet_streams, audio_index);
	F(mp_packet_streams, has_video);
	F(mp_packet_streams, video_index);
	S(mp_packet_read);
	F(mp_packet_read, stream_index);
	F(mp_packet_read, size);
	S(mp_packet_host);
	F(mp_packet_host, opaque);
	F(mp_packet_host, pool_take);
	F(mp_packet_host, alloc);
	F(mp_packet_host, read);
	F(mp_packet_host, log_read_failed);
	F(mp_packet_host, pool_put);
	F(mp_packet_host, streams);
	F(mp_packet_host, packet);
	F(mp_packet_host, push_audio);
	F(mp_packet_host, push_video);
	S(mp_scale_facts);
	F(mp_scale_facts, scale_format);
	F(mp_scale_facts, frame);
	F(mp_scale_facts, has_scaler);
	F(mp_scale_facts, scaler);
	S(mp_scale_host);
	F(mp_scale_host, opaque);
	F(mp_scale_host, facts);
	F(mp_scale_host, free_scaler);
	F(mp_scale_host, set_details);
	F(mp_scale_host, keep_color);
	F(mp_scale_host, get_scaler);
	F(mp_scale_host, log_no_scaler);
	F(mp_scale_host, alloc_picture);
	F(mp_scale_host, log_no_picture);
	F(mp_scale_host, keep_source);
	S(mp_measure_facts);
	F(mp_measure_facts, video_index);
	F(mp_measure_facts, audio_index);
	F(mp_measure_facts, rate_num);
	F(mp_measure_facts, rate_den);
	F(mp_measure_facts, start_time);
	S(mp_measure_packet);
	F(mp_measure_packet, stream_index);
	F(mp_measure_packet, nb_streams);
	F(mp_measure_packet, pts);
	F(mp_measure_packet, dts);
	F(mp_measure_packet, duration);
	S(mp_measure_host);
	F(mp_measure_host, opaque);
	F(mp_measure_host, facts);
	F(mp_measure_host, open);
	F(mp_measure_host, alloc_packet);
	F(mp_measure_host, read);
	F(mp_measure_host, packet);
	F(mp_measure_host, frame_ticks);
	F(mp_measure_host, to_us);
	F(mp_measure_host, unref);
	F(mp_measure_host, position);
	F(mp_measure_host, close);
	F(mp_measure_host, lock_measured);
	F(mp_measure_host, store_unlock);
	S(mp_interrupt_host);
	F(mp_interrupt_host, opaque);
	F(mp_interrupt_host, now);
	F(mp_interrupt_host, last_poll);
	F(mp_interrupt_host, interrupted);
	F(mp_interrupt_host, set_last_poll);
#undef S
#undef F
}
