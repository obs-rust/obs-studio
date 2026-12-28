#include "libobs/build/libobs.pch.h"

/* The reconnect attempt obs_output_signal_stop() starts when an output
 * disconnects and may reconnect (#6928). Moved verbatim out of
 * obs-output.c.h. The C reference's original
 * (libobs.ported-output-reconnect-attempt):
 * obs-output-reconnect-attempt-support.c.h gives it the unity-local helpers
 * of libobs.core-output. */

/* Defined in obs-output-reconnect-attempt-support.c.h. */
static inline bool delay_active(const struct obs_output *output);
static inline void signal_reconnect(struct obs_output *output, uint32_t msec);
static void *reconnect_thread(void *param);

/* was_reconnecting: reconnecting as obs_output_signal_stop() found it,
 * before it may have set it to hold the delay queue (#5722). */
static void output_reconnect(struct obs_output *output, bool was_reconnecting)
{
	uint32_t msec;
	int ret;

	if (was_reconnecting && os_event_try(output->reconnect_stop_event) != EAGAIN) {
		os_atomic_set_bool(&output->reconnecting, false);
		return;
	}

	if (!was_reconnecting) {
		output->reconnect_retry_cur_msec = obs_output_reconnect_first_delay(output->reconnect_retry_sec);
		output->reconnect_retries = 0;
	}

	if (obs_output_reconnect_give_up(output->reconnect_retries, output->reconnect_retry_max)) {
		output->stop_code = OBS_OUTPUT_DISCONNECTED;
		os_atomic_set_bool(&output->reconnecting, false);
		if (delay_active(output))
			os_atomic_set_bool(&output->delay_active, false);
		obs_output_end_data_capture(output);
		return;
	}

	if (!was_reconnecting) {
		os_atomic_set_bool(&output->reconnecting, true);
		os_event_reset(output->reconnect_stop_event);
	}

	if (obs_output_reconnect_grows(output->reconnect_retries)) {
		output->reconnect_retry_cur_msec =
			obs_output_reconnect_next_delay(output->reconnect_retry_cur_msec, output->reconnect_retry_exp);
	}

	output->reconnect_retries++;

	output->stop_code = OBS_OUTPUT_DISCONNECTED;
	/* Read before the thread exists: its next attempt can grow the delay
	 * before the line and the signal below go out (#7014). */
	msec = output->reconnect_retry_cur_msec;
	/* Counted running and flagged before the thread exists, so a destroy
	 * (#7015) and a stop (#6503) from now on wait for it. Counted first: a
	 * stop waits while the flag is set and the thread counts (#7653). */
	os_atomic_inc_long(&output->reconnect_threads_running);
	os_atomic_set_bool(&output->reconnect_thread_active, true);
	ret = pthread_create(&output->reconnect_thread, NULL, &reconnect_thread, output);
	if (ret != 0) {
		blog(LOG_WARNING, "Failed to create reconnect thread");
		os_atomic_set_bool(&output->reconnect_thread_active, false);
		os_atomic_dec_long(&output->reconnect_threads_running);
		os_atomic_set_bool(&output->reconnecting, false);
	} else {
		blog(LOG_INFO, "Output '%s': Reconnecting in %.02f seconds..", output->context.name,
		     (double)(float)(msec / 1000.0));

		signal_reconnect(output, msec);
	}
}
