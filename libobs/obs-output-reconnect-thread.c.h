#include "libobs/build/libobs.pch.h"

/* The thread output_reconnect() starts for each reconnect attempt: it waits
 * out the retry delay, then for a capture still ending, and starts the output
 * again (#6944). Moved verbatim out of obs-output.c.h. The C reference's
 * original (libobs.ported-output-reconnect-thread):
 * obs-output-reconnect-thread-support.c.h gives it the unity-local helper of
 * libobs.core-output. */

/* Defined in obs-output-reconnect-thread-support.c.h. */
static inline bool data_capture_ending(const struct obs_output *output);

/* The capture the failure ended still ends on its own thread, which stops
 * the encoders and deactivates the service; the output counts as active
 * until that thread returns, so obs_output_can_begin_data_capture() refuses
 * the output's start before then, and nothing would try again: the output
 * stayed reconnecting for good when its encoders took longer to stop than
 * the retry delay (upstream obs-studio#14326). Wait for it, a step at a time
 * so that a stop (which signals the event, then joins this thread) is not
 * held up. False when the output is stopped meanwhile. */
static bool reconnect_wait_capture_end(struct obs_output *output)
{
	while (data_capture_ending(output)) {
		if (os_event_timedwait(output->reconnect_stop_event, 10) != ETIMEDOUT)
			return false;
	}
	return true;
}

/* reconnect_thread_active is set by output_reconnect() before it creates the
 * thread, not by the thread: a stop that came in between found it clear and
 * skipped the join (#6503). */
static void *reconnect_thread(void *param)
{
	struct obs_output *output = param;
	bool stopped;

	if (os_event_timedwait(output->reconnect_stop_event, output->reconnect_retry_cur_msec) == ETIMEDOUT &&
	    reconnect_wait_capture_end(output))
		obs_output_actual_start(output);

	stopped = os_event_try(output->reconnect_stop_event) != EAGAIN;
	if (stopped)
		os_atomic_set_bool(&output->reconnecting, false);

	/* A failed attempt (an output whose connect thread signals the
	 * disconnect before its start returns) may already have started the
	 * next reconnect thread: output->reconnect_thread names that one now,
	 * and reconnect_thread_active is its flag, which a stop needs to join
	 * it. Clear the flag only while this is still the current thread
	 * (#6503). */
	if (pthread_equal(output->reconnect_thread, pthread_self()))
		os_atomic_set_bool(&output->reconnect_thread_active, false);

	/* Detach this thread itself, never output->reconnect_thread, which may
	 * name the next one (#6503); a stop joins it instead. Last, so a stop
	 * that comes after the flag is cleared finds nothing to join, and
	 * nothing below touches the output. */
	if (!stopped)
		pthread_detach(pthread_self());
	return NULL;
}
