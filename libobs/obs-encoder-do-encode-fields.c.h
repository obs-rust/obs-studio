#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust do_encode() (#6690), one encode of one frame
 * that receive_video() and send_audio_data() in obs-encoder.c.h call: the
 * do_encode profiler scope, the encoder's encode(<name>) profiler name, its
 * reconfigure_requested flag and the timed info.update(), its timebase and
 * frame rate divisor, os_gettime_ns(), the encode call in its own profiler
 * scope and timed for the source profiler, the append and the fields of an
 * encoder_packet_times entry, and send_off_encoder_packet(). Rust decides
 * which are used, in which order, and computes the packet's timebase. Hidden
 * in libobs: not EXPORT. */

static const char *obs_encoder_do_encode_name = "do_encode";

void obs_encoder_do_encode_profile_start(void);
void obs_encoder_do_encode_profile_start(void)
{
	profile_start(obs_encoder_do_encode_name);
}

void obs_encoder_do_encode_profile_end(void);
void obs_encoder_do_encode_profile_end(void)
{
	profile_end(obs_encoder_do_encode_name);
}

bool obs_encoder_do_encode_profile_name_set(const struct obs_encoder *encoder);
bool obs_encoder_do_encode_profile_name_set(const struct obs_encoder *encoder)
{
	return encoder->profile_encoder_encode_name != NULL;
}

void obs_encoder_do_encode_store_profile_name(struct obs_encoder *encoder);
void obs_encoder_do_encode_store_profile_name(struct obs_encoder *encoder)
{
	encoder->profile_encoder_encode_name =
		profile_store_name(obs_get_profiler_name_store(), "encode(%s)", encoder->context.name);
}

bool obs_encoder_do_encode_reconfigure_requested(const struct obs_encoder *encoder);
bool obs_encoder_do_encode_reconfigure_requested(const struct obs_encoder *encoder)
{
	return encoder->reconfigure_requested;
}

void obs_encoder_do_encode_clear_reconfigure(struct obs_encoder *encoder);
void obs_encoder_do_encode_clear_reconfigure(struct obs_encoder *encoder)
{
	encoder->reconfigure_requested = false;
}

/* Timed for the source profiler (#6085), outside the encode time. */
void obs_encoder_do_encode_update(struct obs_encoder *encoder);
void obs_encoder_do_encode_update(struct obs_encoder *encoder)
{
	const uint64_t start = obs_settings_profiler_begin();
	encoder->info.update(encoder->context.data, encoder->context.settings);
	obs_encoder_settings_profiler_end(encoder, SOURCE_PROFILER_SETTINGS_UPDATE, start);
}

uint32_t obs_encoder_do_encode_timebase_num(const struct obs_encoder *encoder);
uint32_t obs_encoder_do_encode_timebase_num(const struct obs_encoder *encoder)
{
	return encoder->timebase_num;
}

uint32_t obs_encoder_do_encode_timebase_den(const struct obs_encoder *encoder);
uint32_t obs_encoder_do_encode_timebase_den(const struct obs_encoder *encoder)
{
	return encoder->timebase_den;
}

uint32_t obs_encoder_do_encode_frame_rate_divisor(const struct obs_encoder *encoder);
uint32_t obs_encoder_do_encode_frame_rate_divisor(const struct obs_encoder *encoder)
{
	return encoder->frame_rate_divisor;
}

uint64_t obs_encoder_do_encode_now(void);
uint64_t obs_encoder_do_encode_now(void)
{
	return os_gettime_ns();
}

/* info.encode() of frame into pkt, in the encoder's encode(<name>) profiler
 * scope and timed for the source profiler. */
bool obs_encoder_do_encode_encode(struct obs_encoder *encoder, struct encoder_frame *frame, struct encoder_packet *pkt,
				  bool *received);
bool obs_encoder_do_encode_encode(struct obs_encoder *encoder, struct encoder_frame *frame, struct encoder_packet *pkt,
				  bool *received)
{
	profile_start(encoder->profile_encoder_encode_name);
	const uint64_t profiler_start = obs_encoder_profiler_begin();
	bool success = encoder->info.encode(encoder->context.data, frame, pkt, received);
	obs_encoder_profiler_end(encoder, profiler_start);
	profile_end(encoder->profile_encoder_encode_name);
	return success;
}

/* A new zeroed entry at the end of encoder_packet_times. */
struct encoder_packet_time *obs_encoder_do_encode_push_time(struct obs_encoder *encoder);
struct encoder_packet_time *obs_encoder_do_encode_push_time(struct obs_encoder *encoder)
{
	return da_push_back_new(encoder->encoder_packet_times);
}

void obs_encoder_do_encode_fill_time(struct encoder_packet_time *ept, const struct encoder_frame *frame,
				     const uint64_t *frame_cts, uint64_t ferc, uint64_t fer);
void obs_encoder_do_encode_fill_time(struct encoder_packet_time *ept, const struct encoder_frame *frame,
				     const uint64_t *frame_cts, uint64_t ferc, uint64_t fer)
{
	ept->ferc = ferc;
	ept->pts = frame->pts;
	ept->cts = *frame_cts;
	ept->fer = fer;
}

void obs_encoder_do_encode_send_off(struct obs_encoder *encoder, bool success, bool received,
				    struct encoder_packet *pkt);
void obs_encoder_do_encode_send_off(struct obs_encoder *encoder, bool success, bool received,
				    struct encoder_packet *pkt)
{
	send_off_encoder_packet(encoder, success, received, pkt);
}
