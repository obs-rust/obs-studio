/* Test-only build of the private adapter the Rust decoder calls
 * (shared/media-playback/media-playback/decode-ffmpeg.c.h, copied after its
 * precompiled header by build.rs), over the same FFmpeg stand-in and log as
 * the original C (media_decode.c), so Tier 3 compares the calls both make. */
#include "media_decode_env.h"

#include "media-decode-adapter.inc"

size_t oracle_media_decode_layout(size_t *out);

/* struct mp_decode, then the adapter's structs: size, alignment and every
 * field offset, in declaration order. Returns how many values it wrote. */
size_t oracle_media_decode_layout(size_t *out)
{
	size_t n = 0;

	out[n++] = sizeof(struct mp_decode);
	out[n++] = _Alignof(struct mp_decode);
	out[n++] = offsetof(struct mp_decode, m);
	out[n++] = offsetof(struct mp_decode, stream);
	out[n++] = offsetof(struct mp_decode, audio);
	out[n++] = offsetof(struct mp_decode, decoder);
	out[n++] = offsetof(struct mp_decode, hw_ctx);
	out[n++] = offsetof(struct mp_decode, codec);
	out[n++] = offsetof(struct mp_decode, last_duration);
	out[n++] = offsetof(struct mp_decode, frame_pts);
	out[n++] = offsetof(struct mp_decode, next_pts);
	out[n++] = offsetof(struct mp_decode, in_frame);
	out[n++] = offsetof(struct mp_decode, sw_frame);
	out[n++] = offsetof(struct mp_decode, hw_frame);
	out[n++] = offsetof(struct mp_decode, frame);
	out[n++] = offsetof(struct mp_decode, hw_format);
	out[n++] = offsetof(struct mp_decode, got_first_keyframe);
	out[n++] = offsetof(struct mp_decode, key_from_packet);
	out[n++] = offsetof(struct mp_decode, frame_ready);
	out[n++] = offsetof(struct mp_decode, eof);
	out[n++] = offsetof(struct mp_decode, hw);
	out[n++] = offsetof(struct mp_decode, max_luminance);
	out[n++] = offsetof(struct mp_decode, orig_pkt);
	out[n++] = offsetof(struct mp_decode, pkt);
	out[n++] = offsetof(struct mp_decode, packet_pending);
	out[n++] = offsetof(struct mp_decode, packets);

	out[n++] = sizeof(struct obs_media_decode_stream);
	out[n++] = offsetof(struct obs_media_decode_stream, codec);
	out[n++] = offsetof(struct obs_media_decode_stream, time_base);
	out[n++] = sizeof(struct obs_media_decode_side_data);
	out[n++] = offsetof(struct obs_media_decode_side_data, kind);
	out[n++] = offsetof(struct obs_media_decode_side_data, has_luminance);
	out[n++] = offsetof(struct obs_media_decode_side_data, max_luminance);
	out[n++] = offsetof(struct obs_media_decode_side_data, max_cll);
	out[n++] = sizeof(struct obs_media_decode_hw_config);
	out[n++] = offsetof(struct obs_media_decode_hw_config, device);
	out[n++] = offsetof(struct obs_media_decode_hw_config, format);
	out[n++] = offsetof(struct obs_media_decode_hw_config, device_ctx);
	out[n++] = sizeof(struct obs_media_decode_frame);
	out[n++] = offsetof(struct obs_media_decode_frame, best_effort_timestamp);
	out[n++] = offsetof(struct obs_media_decode_frame, duration);
	out[n++] = offsetof(struct obs_media_decode_frame, nb_samples);
	out[n++] = offsetof(struct obs_media_decode_frame, sample_rate);
	out[n++] = offsetof(struct obs_media_decode_frame, format);
	return n;
}
