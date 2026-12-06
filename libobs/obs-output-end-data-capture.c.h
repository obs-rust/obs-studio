#include "libobs/build/libobs.pch.h"

/* Defined by obs-output.c.h in the same core-output unity group. */
static inline bool active(const struct obs_output *output);
static inline bool delay_active(const struct obs_output *output);
static inline bool data_active(struct obs_output *output);
static inline bool data_capture_ending(const struct obs_output *output);
static inline void join_end_data_capture_thread(struct obs_output *output);
static inline void stop_params_init(struct obs_output *output, struct calldata *params);
static inline void signal_stop_params(struct obs_output *output, struct calldata *params);
static void log_frame_info(struct obs_output *output);
static void *end_data_capture_thread(void *data);
static void *shutdown_unstarted_encoders_thread(void *data);

static void obs_output_end_data_capture_internal(obs_output_t *output, bool signal)
{
	int ret;

	if (!obs_output_valid(output, "obs_output_end_data_capture"))
		return;

	os_atomic_set_bool(&output->starting, false);

	if (!active(output) || !data_active(output)) {
		if (signal) {
			/* The output stopped before its data capture began (for
			 * example a stream that failed to connect). Shut down the
			 * encoders it initialized in start(), or they keep their
			 * resources (such as an NVENC session) until the next start.
			 * The next start, and destroy, join the thread first. This
			 * never waits: if an end-capture thread is still running,
			 * leave the encoders to it or to the next stop. */
			/* Before the thread below starts: it clears the encoders'
			 * last errors that the stop signal reports (#2086). */
			struct calldata params;
			stop_params_init(output, &params);
			if (!active(output) && obs_output_stop_encoded(output->info.flags) &&
			    !data_capture_ending(output)) {
				/* A finished one is still unjoined: never waits. */
				join_end_data_capture_thread(output);
				os_atomic_set_bool(&output->end_data_capture_thread_active, true);
				ret = pthread_create(&output->end_data_capture_thread, NULL,
						     shutdown_unstarted_encoders_thread, output);
				if (obs_output_stop_thread_failed(ret))
					os_atomic_set_bool(&output->end_data_capture_thread_active, false);
				else
					os_atomic_set_bool(&output->end_data_capture_thread_joinable, true);
			}
			signal_stop_params(output, &params);
			output->stop_code = OBS_OUTPUT_SUCCESS;
			os_event_signal(output->stopping_event);
		}
		return;
	}

	if (delay_active(output)) {
		os_atomic_set_bool(&output->delay_capturing, false);

		if (obs_output_stop_end_delay(os_atomic_load_long(&output->delay_restart_refs))) {
			os_atomic_set_bool(&output->delay_active, false);
		} else {
			os_event_signal(output->stopping_event);
			return;
		}
	}

	os_atomic_set_bool(&output->data_active, false);

	if (obs_output_stop_has_video(output->info.flags))
		log_frame_info(output);

	join_end_data_capture_thread(output);

	/* Before the thread below starts: stopping the encoders clears the last
	 * errors that the stop signal reports (#2098). */
	struct calldata params = {0};
	if (signal)
		stop_params_init(output, &params);

	os_atomic_set_bool(&output->end_data_capture_thread_active, true);
	ret = pthread_create(&output->end_data_capture_thread, NULL, end_data_capture_thread, output);
	if (obs_output_stop_thread_failed(ret)) {
		blog(LOG_WARNING,
		     "Failed to create end_data_capture_thread "
		     "for output '%s'!",
		     output->context.name);
		end_data_capture_thread(output);
	} else {
		os_atomic_set_bool(&output->end_data_capture_thread_joinable, true);
	}

	if (signal) {
		signal_stop_params(output, &params);
		output->stop_code = OBS_OUTPUT_SUCCESS;
	}
}

void obs_output_end_data_capture(obs_output_t *output)
{
	obs_output_end_data_capture_internal(output, true);
}
