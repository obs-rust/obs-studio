#include "libobs/build/libobs.pch.h"

/* The packet an encoded output without interleaving receives from its
 * encoder (#6740). Moved verbatim out of obs-output.c.h. */

static inline bool data_active(struct obs_output *output);

static void default_encoded_callback(void *param, struct encoder_packet *packet,
				     struct encoder_packet_time *packet_time)
{
	UNUSED_PARAMETER(packet_time);
	struct obs_output *output = param;

	if (data_active(output)) {
		packet->track_idx = get_encoder_index(output, packet);

		os_atomic_set_bool(&output->delivered_packet, true);
		const uint64_t profiler_start = obs_output_profiler_begin();
		output->info.encoded_packet(output->context.data, packet);
		obs_output_profiler_end(&output->profiler, profiler_start);

		if (packet->type == OBS_ENCODER_VIDEO)
			os_atomic_inc_long(&output->total_frames);
	}

	if (output->active_delay_ns)
		obs_encoder_packet_release(packet);
}
