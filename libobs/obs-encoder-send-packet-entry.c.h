#include "libobs/build/libobs.pch.h"

/* The C reference's obs_encoder_send_packet(), which send_off_encoder_packet()
 * in obs-encoder.c.h calls for each encoder callback: the original static
 * send_packet() of obs-encoder-send-packet.c.h, later in the same group
 * (#6680). The hybrid's is the Rust one. */
static inline void send_packet(struct obs_encoder *encoder, struct encoder_callback *cb, struct encoder_packet *packet,
			       struct encoder_packet_time *packet_time);
void obs_encoder_send_packet(struct obs_encoder *encoder, struct encoder_callback *cb, struct encoder_packet *packet,
			     struct encoder_packet_time *packet_time);

void obs_encoder_send_packet(struct obs_encoder *encoder, struct encoder_callback *cb, struct encoder_packet *packet,
			     struct encoder_packet_time *packet_time)
{
	send_packet(encoder, cb, packet, packet_time);
}
