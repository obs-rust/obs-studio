#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust hook_data_capture() (#6917), the body
 * obs_output_begin_data_capture() runs to connect the capture: the flags,
 * the interleave mutex and the packet reset, the addresses of the callbacks
 * the capture connects, the delay fields, the delay log line, and the
 * encoder and raw starts. Rust decides which run and in which order. Hidden
 * in libobs: not EXPORT.
 *
 * hook_data_capture() is static in obs-output.c.h's unity group, where
 * obs_output_begin_data_capture()'s adapter calls it: the forwarder below
 * keeps that name, on the hybrid's Rust body or the C reference's original
 * (libobs.ported-output-hook-data-capture). The callbacks are this group's
 * own addresses, the ones end_data_capture_thread() later disconnects. */

void obs_output_hook_data_capture(struct obs_output *output);

static inline void hook_data_capture(struct obs_output *output)
{
	obs_output_hook_data_capture(output);
}

/* Defined later in libobs.core-output. */
static inline void reset_packet_data(obs_output_t *output);
static inline bool preserve_active(struct obs_output *output);
static inline void start_audio_encoders(struct obs_output *output, encoded_callback_t encoded_callback);
static inline void start_video_encoders(struct obs_output *output, encoded_callback_t encoded_callback);
static inline void start_raw_audio(obs_output_t *output);
static inline void default_raw_video_callback(void *param, struct video_data *frame);

typedef void (*obs_output_hook_data_capture_raw_video_cb)(void *param, struct video_data *frame);

uint32_t obs_output_hook_data_capture_flags(const obs_output_t *output);
uint32_t obs_output_hook_data_capture_flags(const obs_output_t *output)
{
	return output->info.flags;
}

void obs_output_hook_data_capture_lock_interleaved(obs_output_t *output);
void obs_output_hook_data_capture_lock_interleaved(obs_output_t *output)
{
	pthread_mutex_lock(&output->interleaved_mutex);
}

void obs_output_hook_data_capture_reset_packet_data(obs_output_t *output);
void obs_output_hook_data_capture_reset_packet_data(obs_output_t *output)
{
	reset_packet_data(output);
}

void obs_output_hook_data_capture_unlock_interleaved(obs_output_t *output);
void obs_output_hook_data_capture_unlock_interleaved(obs_output_t *output)
{
	pthread_mutex_unlock(&output->interleaved_mutex);
}

encoded_callback_t obs_output_hook_data_capture_interleave_packets(void);
encoded_callback_t obs_output_hook_data_capture_interleave_packets(void)
{
	return interleave_packets;
}

encoded_callback_t obs_output_hook_data_capture_default_encoded_callback(void);
encoded_callback_t obs_output_hook_data_capture_default_encoded_callback(void)
{
	return default_encoded_callback;
}

encoded_callback_t obs_output_hook_data_capture_process_delay(void);
encoded_callback_t obs_output_hook_data_capture_process_delay(void)
{
	return process_delay;
}

uint32_t obs_output_hook_data_capture_delay_sec(const obs_output_t *output);
uint32_t obs_output_hook_data_capture_delay_sec(const obs_output_t *output)
{
	return output->delay_sec;
}

/* The delay fields, in the original's order; delay_active last, so a packet
 * that sees it finds the rest set. */
void obs_output_hook_data_capture_arm_delay(obs_output_t *output, uint64_t active_delay_ns,
					    encoded_callback_t delay_callback);
void obs_output_hook_data_capture_arm_delay(obs_output_t *output, uint64_t active_delay_ns,
					    encoded_callback_t delay_callback)
{
	output->active_delay_ns = active_delay_ns;
	output->delay_cur_flags = output->delay_flags;
	output->delay_callback = delay_callback;
	os_atomic_set_bool(&output->delay_active, true);
}

void obs_output_hook_data_capture_log_delay(obs_output_t *output, uint32_t delay_sec);
void obs_output_hook_data_capture_log_delay(obs_output_t *output, uint32_t delay_sec)
{
	blog(LOG_INFO,
	     "Output '%s': %" PRIu32 " second delay "
	     "active, preserve on disconnect is %s",
	     output->context.name, delay_sec, preserve_active(output) ? "on" : "off");
}

void obs_output_hook_data_capture_start_audio_encoders(obs_output_t *output, encoded_callback_t encoded_callback);
void obs_output_hook_data_capture_start_audio_encoders(obs_output_t *output, encoded_callback_t encoded_callback)
{
	start_audio_encoders(output, encoded_callback);
}

void obs_output_hook_data_capture_start_video_encoders(obs_output_t *output, encoded_callback_t encoded_callback);
void obs_output_hook_data_capture_start_video_encoders(obs_output_t *output, encoded_callback_t encoded_callback)
{
	start_video_encoders(output, encoded_callback);
}

obs_output_hook_data_capture_raw_video_cb obs_output_hook_data_capture_default_raw_video_callback(void);
obs_output_hook_data_capture_raw_video_cb obs_output_hook_data_capture_default_raw_video_callback(void)
{
	return default_raw_video_callback;
}

void obs_output_hook_data_capture_start_raw_video(obs_output_t *output,
						  obs_output_hook_data_capture_raw_video_cb callback);
void obs_output_hook_data_capture_start_raw_video(obs_output_t *output,
						  obs_output_hook_data_capture_raw_video_cb callback)
{
	start_raw_video(output->video, obs_output_get_video_conversion(output), 1, callback, output);
}

void obs_output_hook_data_capture_start_raw_audio(obs_output_t *output);
void obs_output_hook_data_capture_start_raw_audio(obs_output_t *output)
{
	start_raw_audio(output);
}

/* For the C reference's original in its isolated group
 * (obs-output-hook-data-capture-support.c.h): this group's helper. */
bool obs_output_hook_data_capture_preserve_active(struct obs_output *output);
bool obs_output_hook_data_capture_preserve_active(struct obs_output *output)
{
	return preserve_active(output);
}
