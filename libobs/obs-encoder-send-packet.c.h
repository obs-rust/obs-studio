#include "libobs/build/libobs.pch.h"

/* The delivery of one encoded packet to one encoder callback: the first video
 * packet a callback gets waits for a keyframe and carries the encoder's SEI
 * in front of its data. Static; send_off_encoder_packet() in obs-encoder-send-packets.c.h
 * calls send_packet() for each callback under callbacks_mutex. */

static inline bool get_sei(const struct obs_encoder *encoder, uint8_t **sei, size_t *size)
{
	if (encoder->info.get_sei_data)
		return encoder->info.get_sei_data(encoder->context.data, sei, size);
	return false;
}

static void send_first_video_packet(struct obs_encoder *encoder, struct encoder_callback *cb,
				    struct encoder_packet *packet, struct encoder_packet_time *packet_time)
{
	struct encoder_packet first_packet;
	DARRAY(uint8_t) data;
	uint8_t *sei = NULL;
	size_t size = 0;

	/* always wait for first keyframe */
	if (!packet->keyframe)
		return;

	da_init(data);

	bool got = get_sei(encoder, &sei, &size);
	if (!obs_encoder_lifecycle_prepend_sei(got, sei != NULL, size)) {
		cb->new_packet(cb->param, packet, packet_time);
		cb->sent_first_packet = true;
		return;
	}

	da_push_back_array(data, sei, size);
	da_push_back_array(data, packet->data, packet->size);

	first_packet = *packet;
	first_packet.data = data.array;
	first_packet.size = data.num;

	cb->new_packet(cb->param, &first_packet, packet_time);
	cb->sent_first_packet = true;

	da_free(data);
}

static const char *send_packet_name = "send_packet";
static inline void send_packet(struct obs_encoder *encoder, struct encoder_callback *cb, struct encoder_packet *packet,
			       struct encoder_packet_time *packet_time)
{
	profile_start(send_packet_name);
	/* include SEI in first video packet */
	if (!obs_encoder_audio_start_not_video((int)encoder->info.type) && !cb->sent_first_packet)
		send_first_video_packet(encoder, cb, packet, packet_time);
	else
		cb->new_packet(cb->param, packet, packet_time);
	profile_end(send_packet_name);
}
