#include "libobs/build/libobs.pch.h"

/* The two bodies obs_output_end_data_capture_internal() runs on the output's
 * end-capture thread (#6862). Moved verbatim out of obs-output.c.h. */

/* Defined later in libobs.core-output. */
static inline void stop_audio_encoders(obs_output_t *output, encoded_callback_t encoded_callback);
static inline void stop_video_encoders(obs_output_t *output, encoded_callback_t encoded_callback);
static inline void stop_raw_audio(obs_output_t *output);
static inline void default_raw_video_callback(void *param, struct video_data *frame);

static void *end_data_capture_thread(void *data)
{
	encoded_callback_t encoded_callback;
	obs_output_t *output = data;
	bool has_video = obs_output_stop_has_video(output->info.flags);
	bool has_audio = obs_output_stop_has_audio(output->info.flags);

	if (obs_output_stop_encoded(output->info.flags)) {
		if (obs_output_stop_delay_on(output->active_delay_ns))
			encoded_callback = process_delay;
		else
			encoded_callback = obs_output_raw_audio_interleave(has_video, has_audio)
						   ? interleave_packets
						   : default_encoded_callback;

		if (has_video)
			stop_video_encoders(output, encoded_callback);
		if (has_audio)
			stop_audio_encoders(output, encoded_callback);
	} else {
		if (has_video)
			stop_raw_video(output->video, default_raw_video_callback, output);
		if (has_audio)
			stop_raw_audio(output);
	}

	if (obs_output_stop_service(output->info.flags))
		obs_service_deactivate(output->service, false);

	if (obs_output_stop_delay_on(output->active_delay_ns))
		obs_output_cleanup_delay(output);

	os_atomic_set_bool(&output->active, false);
	/* Signal consumers may run immediately on another thread. Publish the
	 * completed teardown state before waking them. */
	do_output_signal(output, "deactivate");
	os_event_signal(output->stopping_event);
	os_atomic_set_bool(&output->end_data_capture_thread_active, false);

	return NULL;
}

static void shutdown_unstarted_encoders(obs_output_t *output)
{
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (output->video_encoders[i])
			obs_encoder_shutdown_unstarted(output->video_encoders[i]);
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (output->audio_encoders[i])
			obs_encoder_shutdown_unstarted(output->audio_encoders[i]);
	}
}

/* Runs on the end-capture thread, so it waits on locks (the video mixes, the
 * graphics context in an encoder's destroy) in the same context as a normal
 * stop, with no lock held and nothing but the output's own joins waiting. */
static void *shutdown_unstarted_encoders_thread(void *data)
{
	obs_output_t *output = data;
	shutdown_unstarted_encoders(output);
	os_atomic_set_bool(&output->end_data_capture_thread_active, false);
	return NULL;
}
