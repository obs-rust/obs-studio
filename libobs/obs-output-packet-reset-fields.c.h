#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust reset_packet_data(), preserve_active() and
 * begin_delayed_capture(): the output's packet bookkeeping (the audio state,
 * each video track's packet-time ring, received flag, video offset and highest
 * timestamp, each audio track's offset), the interleaved queue, the delay
 * flags and the capturing flag, the interleaved mutex and the two
 * delayed-capture signals. Rust decides what to clear, in which order, and
 * both routes of a delayed capture; C keeps every field, free_packets(), the
 * lock, the atomics and the signals, so no layout is mirrored. The C reference
 * (obs-output-packet-reset.c.h) reaches the same steps through the entries
 * below.
 *
 * The three functions are statics of obs-output.c.h's unity group:
 * hook_data_capture() calls reset_packet_data() and preserve_active(), and
 * obs-output-begin-data-capture-fields.c.h declares begin_delayed_capture().
 * The inline forwarders below keep those names for those calls, on the
 * hybrid's Rust bodies or on the C reference's originals
 * (libobs.ported-output-packet-reset). */

/* Defined by obs-output.c.h later in this core unity group. */
static inline bool delay_capturing(const struct obs_output *output);
static inline bool reconnecting(const struct obs_output *output);
static inline void signal_start(struct obs_output *output);
static inline void signal_reconnect_success(struct obs_output *output);

void obs_output_packet_reset_packet_data(obs_output_t *output);
bool obs_output_packet_reset_preserve_active(obs_output_t *output);
bool obs_output_packet_reset_begin_delayed_capture(obs_output_t *output);
void obs_output_packet_reset_clear_received_audio(obs_output_t *output);
void obs_output_packet_reset_clear_highest_audio_ts(obs_output_t *output);
void obs_output_packet_reset_clear_packet_times(obs_output_t *output, size_t slot);
void obs_output_packet_reset_clear_received_video(obs_output_t *output, size_t slot);
void obs_output_packet_reset_clear_video_offset(obs_output_t *output, size_t slot);
void obs_output_packet_reset_set_highest_video_ts_min(obs_output_t *output, size_t slot);
void obs_output_packet_reset_clear_audio_offset(obs_output_t *output, size_t slot);
void obs_output_packet_reset_free_packets(obs_output_t *output);
uint32_t obs_output_packet_reset_delay_flags(const obs_output_t *output);
bool obs_output_packet_reset_delay_capturing(const obs_output_t *output);
void obs_output_packet_reset_lock_interleaved(obs_output_t *output);
void obs_output_packet_reset_unlock_interleaved(obs_output_t *output);
void obs_output_packet_reset_set_delay_capturing(obs_output_t *output);
bool obs_output_packet_reset_reconnecting(const obs_output_t *output);
void obs_output_packet_reset_signal_reconnect_success(obs_output_t *output);
void obs_output_packet_reset_clear_reconnecting(obs_output_t *output);
void obs_output_packet_reset_signal_start(obs_output_t *output);

static inline void reset_packet_data(obs_output_t *output)
{
	obs_output_packet_reset_packet_data(output);
}

static inline bool preserve_active(struct obs_output *output)
{
	return obs_output_packet_reset_preserve_active(output);
}

static inline bool begin_delayed_capture(obs_output_t *output)
{
	return obs_output_packet_reset_begin_delayed_capture(output);
}

void obs_output_packet_reset_clear_received_audio(obs_output_t *output)
{
	output->received_audio = false;
}

void obs_output_packet_reset_clear_highest_audio_ts(obs_output_t *output)
{
	output->highest_audio_ts = 0;
}

void obs_output_packet_reset_clear_packet_times(obs_output_t *output, size_t slot)
{
	output->encoder_packet_times[slot].num = 0;
}

void obs_output_packet_reset_clear_received_video(obs_output_t *output, size_t slot)
{
	output->received_video[slot] = false;
}

void obs_output_packet_reset_clear_video_offset(obs_output_t *output, size_t slot)
{
	output->video_offsets[slot] = 0;
}

void obs_output_packet_reset_set_highest_video_ts_min(obs_output_t *output, size_t slot)
{
	output->highest_video_ts[slot] = INT64_MIN;
}

void obs_output_packet_reset_clear_audio_offset(obs_output_t *output, size_t slot)
{
	output->audio_offsets[slot] = 0;
}

void obs_output_packet_reset_free_packets(obs_output_t *output)
{
	free_packets(output);
}

uint32_t obs_output_packet_reset_delay_flags(const obs_output_t *output)
{
	return output->delay_flags;
}

bool obs_output_packet_reset_delay_capturing(const obs_output_t *output)
{
	return delay_capturing(output);
}

void obs_output_packet_reset_lock_interleaved(obs_output_t *output)
{
	pthread_mutex_lock(&output->interleaved_mutex);
}

void obs_output_packet_reset_unlock_interleaved(obs_output_t *output)
{
	pthread_mutex_unlock(&output->interleaved_mutex);
}

void obs_output_packet_reset_set_delay_capturing(obs_output_t *output)
{
	os_atomic_set_bool(&output->delay_capturing, true);
}

bool obs_output_packet_reset_reconnecting(const obs_output_t *output)
{
	return reconnecting(output);
}

void obs_output_packet_reset_signal_reconnect_success(obs_output_t *output)
{
	signal_reconnect_success(output);
}

void obs_output_packet_reset_clear_reconnecting(obs_output_t *output)
{
	os_atomic_set_bool(&output->reconnecting, false);
}

void obs_output_packet_reset_signal_start(obs_output_t *output)
{
	signal_start(output);
}
