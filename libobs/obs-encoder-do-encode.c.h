#include "libobs/build/libobs.pch.h"

/* One encode of one frame: the requested reconfigure, the encode call, the
 * frame timing entry and the hand-off to send_off_encoder_packet(). Called by
 * receive_video() and send_audio_data() in obs-encoder.c.h. */

static const char *do_encode_name = "do_encode";
bool do_encode(struct obs_encoder *encoder, struct encoder_frame *frame, const uint64_t *frame_cts)
{
	profile_start(do_encode_name);
	if (!encoder->profile_encoder_encode_name)
		encoder->profile_encoder_encode_name =
			profile_store_name(obs_get_profiler_name_store(), "encode(%s)", encoder->context.name);

	struct encoder_packet pkt = {0};
	bool received = false;
	bool success;
	uint64_t fer_ts = 0;

	if (encoder->reconfigure_requested) {
		encoder->reconfigure_requested = false;
		/* Timed for the source profiler (#6085), outside the encode
		 * time */
		const uint64_t start = obs_settings_profiler_begin();
		encoder->info.update(encoder->context.data, encoder->context.settings);
		obs_encoder_settings_profiler_end(encoder, SOURCE_PROFILER_SETTINGS_UPDATE, start);
	}

	struct obs_encoder_packet_timebase timebase = obs_encoder_packet_ts_timebase(
		encoder->timebase_num, encoder->timebase_den, encoder->frame_rate_divisor);
	pkt.timebase_num = timebase.num;
	pkt.timebase_den = timebase.den;
	pkt.encoder = encoder;

	/* Get the frame encode request timestamp. This
	 * needs to be read just before the encode request.
	 */
	fer_ts = os_gettime_ns();

	profile_start(encoder->profile_encoder_encode_name);
	const uint64_t profiler_start = obs_encoder_profiler_begin();
	success = encoder->info.encode(encoder->context.data, frame, &pkt, &received);
	obs_encoder_profiler_end(encoder, profiler_start);
	profile_end(encoder->profile_encoder_encode_name);

	/* Generate and enqueue the frame timing metrics, namely
	 * the CTS (composition time), FER (frame encode request), FERC
	 * (frame encode request complete) and current PTS. PTS is used to
	 * associate the frame timing data with the encode packet. */
	if (frame_cts) {
		struct encoder_packet_time *ept = da_push_back_new(encoder->encoder_packet_times);
		// Get the frame encode request complete timestamp
		if (success) {
			ept->ferc = os_gettime_ns();
		} else {
			// Encode had error, set ferc to 0
			ept->ferc = 0;
		}
		ept->pts = frame->pts;
		ept->cts = *frame_cts;
		ept->fer = fer_ts;
	}
	send_off_encoder_packet(encoder, success, received, &pkt);

	profile_end(do_encode_name);

	return success;
}
