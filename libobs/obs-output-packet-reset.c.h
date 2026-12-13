#include "libobs/build/libobs.pch.h"

/* reset_packet_data(), preserve_active() and begin_delayed_capture(), moved
 * out of obs-output.c.h byte for byte (#NNNN). reset_packet_data() empties the
 * packet bookkeeping the interleaver fills (the per-track packet-time arrays,
 * the received flags, the offsets, the highest timestamps and the interleaved
 * queue); preserve_active() answers whether a reconnect holds the delayed
 * queue; begin_delayed_capture() starts capturing behind an active delay.
 * hook_data_capture() and obs_output_begin_data_capture() reach them by name,
 * obs-output-begin-data-capture-fields.c.h declares begin_delayed_capture(),
 * and free_packets() is obs-output-interleave.c.h's export. */

/* Defined by obs-output.c.h later in this core unity group. */
static inline bool delay_capturing(const struct obs_output *output);
static inline bool reconnecting(const struct obs_output *output);
static inline void signal_start(struct obs_output *output);
static inline void signal_reconnect_success(struct obs_output *output);

static void reset_packet_data(obs_output_t *output)
{
	output->received_audio = false;
	output->highest_audio_ts = 0;

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		output->encoder_packet_times[i].num = 0;
	}

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		output->received_video[i] = false;
		output->video_offsets[i] = 0;
		output->highest_video_ts[i] = INT64_MIN;
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		output->audio_offsets[i] = 0;

	free_packets(output);
}

static inline bool preserve_active(struct obs_output *output)
{
	return (output->delay_flags & OBS_OUTPUT_DELAY_PRESERVE) != 0;
}

static bool begin_delayed_capture(obs_output_t *output)
{
	if (delay_capturing(output))
		return false;

	pthread_mutex_lock(&output->interleaved_mutex);
	reset_packet_data(output);
	os_atomic_set_bool(&output->delay_capturing, true);
	pthread_mutex_unlock(&output->interleaved_mutex);

	if (reconnecting(output)) {
		signal_reconnect_success(output);
		os_atomic_set_bool(&output->reconnecting, false);
	} else {
		signal_start(output);
	}

	return true;
}
