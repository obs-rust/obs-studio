#include "libobs/build/libobs.pch.h"

/* The body obs_output_begin_data_capture() runs to connect the capture
 * (#6917). Moved verbatim out of obs-output.c.h. */

/* Defined later in libobs.core-output. */
static inline bool flag_encoded(const struct obs_output *output);
static inline bool flag_video(const struct obs_output *output);
static inline bool flag_audio(const struct obs_output *output);
static inline void reset_packet_data(obs_output_t *output);
static inline bool preserve_active(struct obs_output *output);
static inline void start_audio_encoders(struct obs_output *output, encoded_callback_t encoded_callback);
static inline void start_video_encoders(struct obs_output *output, encoded_callback_t encoded_callback);
static inline void start_raw_audio(obs_output_t *output);

static void hook_data_capture(struct obs_output *output)
{
	encoded_callback_t encoded_callback;
	bool has_video = flag_video(output);
	bool has_audio = flag_audio(output);

	if (flag_encoded(output)) {
		pthread_mutex_lock(&output->interleaved_mutex);
		reset_packet_data(output);
		pthread_mutex_unlock(&output->interleaved_mutex);

		encoded_callback = obs_output_raw_audio_interleave(has_video, has_audio) ? interleave_packets
											 : default_encoded_callback;

		if (obs_output_raw_audio_delay_on(output->delay_sec)) {
			output->active_delay_ns = obs_output_raw_audio_delay_ns(output->delay_sec);
			output->delay_cur_flags = output->delay_flags;
			output->delay_callback = encoded_callback;
			encoded_callback = process_delay;
			os_atomic_set_bool(&output->delay_active, true);

			blog(LOG_INFO,
			     "Output '%s': %" PRIu32 " second delay "
			     "active, preserve on disconnect is %s",
			     output->context.name, output->delay_sec, preserve_active(output) ? "on" : "off");
		}

		if (has_audio)
			start_audio_encoders(output, encoded_callback);
		if (has_video)
			start_video_encoders(output, encoded_callback);
	} else {
		if (has_video)
			start_raw_video(output->video, obs_output_get_video_conversion(output), 1,
					default_raw_video_callback, output);
		if (has_audio)
			start_raw_audio(output);
	}
}
