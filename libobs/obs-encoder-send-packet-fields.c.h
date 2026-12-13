#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_encoder_send_packet() (#6680), the
 * delivery of one encoded packet to one encoder callback that
 * send_off_encoder_packet() in obs-encoder-send-packets.c.h asks for each callback under
 * callbacks_mutex: the send_packet profiler scope, the encoder's type and
 * get_sei_data(), the callback's sent_first_packet and new_packet(), the
 * packet's keyframe flag, data and size, and the copy of a packet with other
 * data. Rust decides which are used, in which order, and builds the SEI copy's
 * data. Hidden in libobs: not EXPORT. */

void obs_encoder_send_packet(struct obs_encoder *encoder, struct encoder_callback *cb, struct encoder_packet *packet,
			     struct encoder_packet_time *packet_time);

static const char *obs_encoder_send_packet_profile_name = "send_packet";

void obs_encoder_send_packet_profile_start(void);
void obs_encoder_send_packet_profile_start(void)
{
	profile_start(obs_encoder_send_packet_profile_name);
}

void obs_encoder_send_packet_profile_end(void);
void obs_encoder_send_packet_profile_end(void)
{
	profile_end(obs_encoder_send_packet_profile_name);
}

int obs_encoder_send_packet_type(const struct obs_encoder *encoder);
int obs_encoder_send_packet_type(const struct obs_encoder *encoder)
{
	return (int)encoder->info.type;
}

bool obs_encoder_send_packet_sent_first(const struct encoder_callback *cb);
bool obs_encoder_send_packet_sent_first(const struct encoder_callback *cb)
{
	return cb->sent_first_packet;
}

void obs_encoder_send_packet_set_sent_first(struct encoder_callback *cb);
void obs_encoder_send_packet_set_sent_first(struct encoder_callback *cb)
{
	cb->sent_first_packet = true;
}

bool obs_encoder_send_packet_keyframe(const struct encoder_packet *packet);
bool obs_encoder_send_packet_keyframe(const struct encoder_packet *packet)
{
	return packet->keyframe;
}

const uint8_t *obs_encoder_send_packet_data(const struct encoder_packet *packet);
const uint8_t *obs_encoder_send_packet_data(const struct encoder_packet *packet)
{
	return packet->data;
}

size_t obs_encoder_send_packet_size(const struct encoder_packet *packet);
size_t obs_encoder_send_packet_size(const struct encoder_packet *packet)
{
	return packet->size;
}

bool obs_encoder_send_packet_has_get_sei(const struct obs_encoder *encoder);
bool obs_encoder_send_packet_has_get_sei(const struct obs_encoder *encoder)
{
	return encoder->info.get_sei_data != NULL;
}

/* The plugin's get_sei_data(), which the caller has checked is there. */
bool obs_encoder_send_packet_get_sei(const struct obs_encoder *encoder, uint8_t **sei, size_t *size);
bool obs_encoder_send_packet_get_sei(const struct obs_encoder *encoder, uint8_t **sei, size_t *size)
{
	return encoder->info.get_sei_data(encoder->context.data, sei, size);
}

void obs_encoder_send_packet_new_packet(struct encoder_callback *cb, struct encoder_packet *packet,
					struct encoder_packet_time *packet_time);
void obs_encoder_send_packet_new_packet(struct encoder_callback *cb, struct encoder_packet *packet,
					struct encoder_packet_time *packet_time)
{
	cb->new_packet(cb->param, packet, packet_time);
}

/* The callback gets a copy of the packet whose data is `data`. */
void obs_encoder_send_packet_new_packet_data(struct encoder_callback *cb, const struct encoder_packet *packet,
					     uint8_t *data, size_t size, struct encoder_packet_time *packet_time);
void obs_encoder_send_packet_new_packet_data(struct encoder_callback *cb, const struct encoder_packet *packet,
					     uint8_t *data, size_t size, struct encoder_packet_time *packet_time)
{
	struct encoder_packet copy = *packet;
	copy.data = data;
	copy.size = size;
	cb->new_packet(cb->param, &copy, packet_time);
}
