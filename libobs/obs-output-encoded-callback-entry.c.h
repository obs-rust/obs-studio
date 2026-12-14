#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_encoded_callback(), which the encoders
 * reach through the forwarder of obs-output-encoded-callback-fields.c.h:
 * the original static default_encoded_callback() of
 * obs-output-encoded-callback.c.h, later in the same group (#6740). The
 * hybrid's is the Rust one. */
static void default_encoded_callback(void *param, struct encoder_packet *packet,
				     struct encoder_packet_time *packet_time);
void obs_output_encoded_callback(void *param, struct encoder_packet *packet, struct encoder_packet_time *packet_time);

void obs_output_encoded_callback(void *param, struct encoder_packet *packet, struct encoder_packet_time *packet_time)
{
	default_encoded_callback(param, packet, packet_time);
}
