#include "libobs/build/libobs.pch.h"

/* The hand-off of one encoded packet: its system timestamps, its timing entry
 * and every encoder callback, newest first. Called by do_encode() in
 * obs-encoder.c.h and by the GPU encode thread (obs-video-gpu-encode.c.h). */

void full_stop(struct obs_encoder *encoder);
void obs_encoder_send_packet(struct obs_encoder *encoder, struct encoder_callback *cb, struct encoder_packet *packet,
			     struct encoder_packet_time *packet_time);

void send_off_encoder_packet(obs_encoder_t *encoder, bool success, bool received, struct encoder_packet *pkt)
{
	if (!success) {
		blog(LOG_ERROR, "Error encoding with encoder '%s'", encoder->context.name);
		full_stop(encoder);
		return;
	}

	if (received) {
		if (!os_atomic_load_bool(&encoder->first_received)) {
			encoder->offset_usec = obs_encoder_packet_ts_dts_usec(pkt->dts, pkt->timebase_den);
			os_atomic_set_bool(&encoder->first_received, true);
		}

		/* we use system time here to ensure sync with other encoders,
		 * you do not want to use relative timestamps here */
		pkt->dts_usec = obs_encoder_packet_ts_system(
			encoder->start_ts, obs_encoder_packet_ts_dts_usec(pkt->dts, pkt->timebase_den),
			encoder->offset_usec);
		pkt->sys_dts_usec = pkt->dts_usec;

		pthread_mutex_lock(&encoder->pause.mutex);
		pkt->sys_dts_usec = obs_encoder_packet_ts_paused(pkt->sys_dts_usec, encoder->pause.ts_offset);
		pthread_mutex_unlock(&encoder->pause.mutex);

		/* Find the encoder packet timing entry in the encoder
		 * timing array with the corresponding PTS value, then remove
		 * the entry from the array to ensure it doesn't continuously fill.
		 */
		struct encoder_packet_time ept_local;
		bool found_ept = false;
		if (pkt->type == OBS_ENCODER_VIDEO) {
			size_t idx = obs_encoder_packet_ts_find(encoder->encoder_packet_times.array,
								encoder->encoder_packet_times.num, pkt->pts);
			if (idx != OBS_ENCODER_PACKET_TS_NOT_FOUND) {
				ept_local = encoder->encoder_packet_times.array[idx];
				da_erase(encoder->encoder_packet_times, idx);
				found_ept = true;
			}
			if (!found_ept)
				blog(LOG_DEBUG, "%s: Encoder packet timing for PTS %" PRId64 " not found", __func__,
				     pkt->pts);
		}

		pthread_mutex_lock(&encoder->callbacks_mutex);

		for (size_t i = encoder->callbacks.num; i > 0; i--) {
			struct encoder_callback *cb;
			cb = encoder->callbacks.array + (i - 1);
			obs_encoder_send_packet(encoder, cb, pkt, found_ept ? &ept_local : NULL);
		}

		pthread_mutex_unlock(&encoder->callbacks_mutex);

		// Count number of video frames successfully encoded
		if (pkt->type == OBS_ENCODER_VIDEO)
			encoder->encoded_frames++;
	}
}
