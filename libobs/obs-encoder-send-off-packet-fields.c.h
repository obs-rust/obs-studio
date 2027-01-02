#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust send_off_encoder_packet() (#6687), the
 * hand-off of one encoded packet that do_encode() (obs-encoder-do-encode.c.h) and the
 * GPU encode thread (obs-video-gpu-encode.c.h) call after each encode: the
 * error log and full_stop(), the debug log, obs_encoder_send_packet() for one
 * entry of the callback list, and the frame count. The callback list, the start
 * times, the packet times with the offset, and the pause record have their own
 * owners (obs-encoder-callbacks-fields.c.h, obs-encoder-timing-fields.c.h,
 * obs-encoder-frames-fields.c.h, obs-pause-record-fields.c.h, #7706). Rust
 * decides which are used, in which order, and computes every timestamp. Hidden in
 * libobs: not EXPORT. */

void full_stop(struct obs_encoder *encoder);
void send_off_encoder_packet(obs_encoder_t *encoder, bool success, bool received, struct encoder_packet *pkt);
void obs_encoder_send_packet(struct obs_encoder *encoder, struct encoder_callback *cb, struct encoder_packet *packet,
			     struct encoder_packet_time *packet_time);

void obs_encoder_send_off_log_error(const struct obs_encoder *encoder);
void obs_encoder_send_off_log_error(const struct obs_encoder *encoder)
{
	blog(LOG_ERROR, "Error encoding with encoder '%s'", encoder->context.name);
}

void obs_encoder_send_off_full_stop(struct obs_encoder *encoder);
void obs_encoder_send_off_full_stop(struct obs_encoder *encoder)
{
	full_stop(encoder);
}

void obs_encoder_send_off_log_no_time(int64_t pts);
void obs_encoder_send_off_log_no_time(int64_t pts)
{
	blog(LOG_DEBUG, "%s: Encoder packet timing for PTS %" PRId64 " not found", "send_off_encoder_packet", pts);
}

/* obs_encoder_send_packet() for callback idx (< the count), under
 * callbacks_mutex. */
void obs_encoder_send_off_send(struct obs_encoder *encoder, struct encoder_callback *cb, struct encoder_packet *pkt,
			       struct encoder_packet_time *packet_time);
void obs_encoder_send_off_send(struct obs_encoder *encoder, struct encoder_callback *cb, struct encoder_packet *pkt,
			       struct encoder_packet_time *packet_time)
{
	obs_encoder_send_packet(encoder, cb, pkt, packet_time);
}

void obs_encoder_send_off_count_frame(struct obs_encoder *encoder);
void obs_encoder_send_off_count_frame(struct obs_encoder *encoder)
{
	encoder->encoded_frames++;
}
