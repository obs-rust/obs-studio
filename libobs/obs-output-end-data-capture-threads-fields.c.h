#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust end_data_capture_thread(),
 * shutdown_unstarted_encoders() and shutdown_unstarted_encoders_thread()
 * (#6862), the two bodies obs_output_end_data_capture_internal() runs on the
 * output's end-capture thread: the flags and the delay, the addresses of the
 * callbacks the capture connected, the encoder and raw stops, the service,
 * the delay cleanup, the two atomics, the "deactivate" signal, the stopping
 * event and the slot shutdowns. Rust decides which run and in which order.
 * Hidden in libobs: not EXPORT.
 *
 * The three are static in obs-output.c.h's unity group, where
 * obs_output_end_data_capture_internal()'s adapter starts them: the
 * forwarders below keep those names, on the hybrid's Rust bodies or the C
 * reference's originals (libobs.ported-output-end-data-capture-threads). The
 * callbacks are this group's own addresses, the ones hook_data_capture()
 * connected, so each disconnect names the callback its connect did. */

void *obs_output_end_data_capture_thread(void *data);
void obs_output_shutdown_unstarted_encoders(obs_output_t *output);
void *obs_output_shutdown_unstarted_encoders_thread(void *data);

static inline void *end_data_capture_thread(void *data)
{
	return obs_output_end_data_capture_thread(data);
}

static inline void shutdown_unstarted_encoders(obs_output_t *output)
{
	obs_output_shutdown_unstarted_encoders(output);
}

static inline void *shutdown_unstarted_encoders_thread(void *data)
{
	return obs_output_shutdown_unstarted_encoders_thread(data);
}

/* Defined later in libobs.core-output. */
static inline void stop_audio_encoders(obs_output_t *output, encoded_callback_t encoded_callback);
static inline void stop_video_encoders(obs_output_t *output, encoded_callback_t encoded_callback);
static inline void stop_raw_audio(obs_output_t *output);
static inline void default_raw_video_callback(void *param, struct video_data *frame);

typedef void (*obs_output_end_capture_threads_raw_video_cb)(void *param, struct video_data *frame);

uint32_t obs_output_end_capture_threads_flags(const obs_output_t *output);
uint32_t obs_output_end_capture_threads_flags(const obs_output_t *output)
{
	return output->info.flags;
}

uint64_t obs_output_end_capture_threads_active_delay_ns(const obs_output_t *output);
uint64_t obs_output_end_capture_threads_active_delay_ns(const obs_output_t *output)
{
	return output->active_delay_ns;
}

encoded_callback_t obs_output_end_capture_threads_process_delay(void);
encoded_callback_t obs_output_end_capture_threads_process_delay(void)
{
	return process_delay;
}

encoded_callback_t obs_output_end_capture_threads_interleave_packets(void);
encoded_callback_t obs_output_end_capture_threads_interleave_packets(void)
{
	return interleave_packets;
}

encoded_callback_t obs_output_end_capture_threads_default_encoded_callback(void);
encoded_callback_t obs_output_end_capture_threads_default_encoded_callback(void)
{
	return default_encoded_callback;
}

void obs_output_end_capture_threads_stop_video_encoders(obs_output_t *output, encoded_callback_t encoded_callback);
void obs_output_end_capture_threads_stop_video_encoders(obs_output_t *output, encoded_callback_t encoded_callback)
{
	stop_video_encoders(output, encoded_callback);
}

void obs_output_end_capture_threads_stop_audio_encoders(obs_output_t *output, encoded_callback_t encoded_callback);
void obs_output_end_capture_threads_stop_audio_encoders(obs_output_t *output, encoded_callback_t encoded_callback)
{
	stop_audio_encoders(output, encoded_callback);
}

obs_output_end_capture_threads_raw_video_cb obs_output_end_capture_threads_default_raw_video_callback(void);
obs_output_end_capture_threads_raw_video_cb obs_output_end_capture_threads_default_raw_video_callback(void)
{
	return default_raw_video_callback;
}

void obs_output_end_capture_threads_stop_raw_video(obs_output_t *output,
						   obs_output_end_capture_threads_raw_video_cb callback);
void obs_output_end_capture_threads_stop_raw_video(obs_output_t *output,
						   obs_output_end_capture_threads_raw_video_cb callback)
{
	stop_raw_video(output->video, callback, output);
}

void obs_output_end_capture_threads_stop_raw_audio(obs_output_t *output);
void obs_output_end_capture_threads_stop_raw_audio(obs_output_t *output)
{
	stop_raw_audio(output);
}

void obs_output_end_capture_threads_deactivate_service(obs_output_t *output);
void obs_output_end_capture_threads_deactivate_service(obs_output_t *output)
{
	obs_service_deactivate(output->service, false);
}

void obs_output_end_capture_threads_cleanup_delay(obs_output_t *output);
void obs_output_end_capture_threads_cleanup_delay(obs_output_t *output)
{
	obs_output_cleanup_delay(output);
}

void obs_output_end_capture_threads_clear_active(obs_output_t *output);
void obs_output_end_capture_threads_clear_active(obs_output_t *output)
{
	os_atomic_set_bool(&output->active, false);
}

/* Signal consumers may run immediately on another thread: Rust clears
 * `active` first, so the completed teardown state is published before they
 * wake. */
void obs_output_end_capture_threads_signal_deactivate(obs_output_t *output);
void obs_output_end_capture_threads_signal_deactivate(obs_output_t *output)
{
	do_output_signal(output, "deactivate");
}

void obs_output_end_capture_threads_signal_stopping(obs_output_t *output);
void obs_output_end_capture_threads_signal_stopping(obs_output_t *output)
{
	os_event_signal(output->stopping_event);
}

void obs_output_end_capture_threads_clear_end_thread_active(obs_output_t *output);
void obs_output_end_capture_threads_clear_end_thread_active(obs_output_t *output)
{
	os_atomic_set_bool(&output->end_data_capture_thread_active, false);
}

/* The slot's encoder: video_encoders[idx] or audio_encoders[idx]. Rust keeps
 * idx below MAX_OUTPUT_VIDEO_ENCODERS or MAX_OUTPUT_AUDIO_ENCODERS. */
static inline obs_encoder_t *obs_output_end_capture_threads_slot(const obs_output_t *output, bool video, size_t idx)
{
	return video ? output->video_encoders[idx] : output->audio_encoders[idx];
}

bool obs_output_end_capture_threads_has_encoder(const obs_output_t *output, bool video, size_t idx);
bool obs_output_end_capture_threads_has_encoder(const obs_output_t *output, bool video, size_t idx)
{
	return obs_output_end_capture_threads_slot(output, video, idx) != NULL;
}

void obs_output_end_capture_threads_shutdown_unstarted(obs_output_t *output, bool video, size_t idx);
void obs_output_end_capture_threads_shutdown_unstarted(obs_output_t *output, bool video, size_t idx)
{
	obs_encoder_shutdown_unstarted(obs_output_end_capture_threads_slot(output, video, idx));
}
