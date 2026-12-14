#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust default_encoded_callback() (#6740), the
 * packet an encoded output without interleaving receives from its encoder:
 * data_active(), the packet's track index, the delivered flag, the output
 * profiler's begin and end, the plugin's encoded_packet, the packet type,
 * the total_frames count, the delay and the packet release. Rust decides
 * which run and in which order. Hidden in libobs: not EXPORT.
 *
 * default_encoded_callback() is static in obs-output.c.h's unity group,
 * where hook_data_capture() connects it and end_data_capture_thread()
 * disconnects it: the inline forwarder below keeps that name (and one
 * address) for both, on the hybrid's Rust body or the C reference's
 * original (libobs.ported-output-encoded-callback). */

static inline bool data_active(struct obs_output *output);

void obs_output_encoded_callback(void *param, struct encoder_packet *packet, struct encoder_packet_time *packet_time);

static inline void default_encoded_callback(void *param, struct encoder_packet *packet,
					    struct encoder_packet_time *packet_time)
{
	obs_output_encoded_callback(param, packet, packet_time);
}

bool obs_output_encoded_callback_data_active(struct obs_output *output);
bool obs_output_encoded_callback_data_active(struct obs_output *output)
{
	return data_active(output);
}

void obs_output_encoded_callback_set_track_index(struct obs_output *output, struct encoder_packet *packet);
void obs_output_encoded_callback_set_track_index(struct obs_output *output, struct encoder_packet *packet)
{
	packet->track_idx = get_encoder_index(output, packet);
}

void obs_output_encoded_callback_mark_delivered(struct obs_output *output);
void obs_output_encoded_callback_mark_delivered(struct obs_output *output)
{
	os_atomic_set_bool(&output->delivered_packet, true);
}

uint64_t obs_output_encoded_callback_profiler_begin(void);
uint64_t obs_output_encoded_callback_profiler_begin(void)
{
	return obs_output_profiler_begin();
}

void obs_output_encoded_callback_encoded_packet(struct obs_output *output, struct encoder_packet *packet);
void obs_output_encoded_callback_encoded_packet(struct obs_output *output, struct encoder_packet *packet)
{
	output->info.encoded_packet(output->context.data, packet);
}

void obs_output_encoded_callback_profiler_end(struct obs_output *output, uint64_t start);
void obs_output_encoded_callback_profiler_end(struct obs_output *output, uint64_t start)
{
	obs_output_profiler_end(&output->profiler, start);
}

bool obs_output_encoded_callback_is_video(const struct encoder_packet *packet);
bool obs_output_encoded_callback_is_video(const struct encoder_packet *packet)
{
	return packet->type == OBS_ENCODER_VIDEO;
}

void obs_output_encoded_callback_count_frame(struct obs_output *output);
void obs_output_encoded_callback_count_frame(struct obs_output *output)
{
	os_atomic_inc_long(&output->total_frames);
}

bool obs_output_encoded_callback_delay_active(const struct obs_output *output);
bool obs_output_encoded_callback_delay_active(const struct obs_output *output)
{
	return output->active_delay_ns != 0;
}

void obs_output_encoded_callback_release_packet(struct encoder_packet *packet);
void obs_output_encoded_callback_release_packet(struct encoder_packet *packet)
{
	obs_encoder_packet_release(packet);
}
