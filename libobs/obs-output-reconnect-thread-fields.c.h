#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust reconnect_thread() (#6944), the body of the
 * thread output_reconnect() starts for each reconnect attempt: the retry
 * delay, the waits on the stop event, the capture still ending, the start and
 * the reconnecting flag. Rust decides which run and in which order, and owns
 * the thread (#7705). Hidden in libobs: not EXPORT. */

/* data_capture_ending(): the Rust owner's (#7705), or the C reference's of
 * obs-output-end-data-capture-reference.c.h. */
bool obs_output_data_capture_ending(const struct obs_output *output);

uint32_t obs_output_reconnect_thread_retry_cur_msec(const obs_output_t *output);
uint32_t obs_output_reconnect_thread_retry_cur_msec(const obs_output_t *output)
{
	return output->reconnect_retry_cur_msec;
}

/* os_event_timedwait() on the stop event: true when it timed out, false when
 * the event is set (a stop) or the wait failed. */
bool obs_output_reconnect_thread_wait_timed_out(obs_output_t *output, uint32_t msec);
bool obs_output_reconnect_thread_wait_timed_out(obs_output_t *output, uint32_t msec)
{
	return os_event_timedwait(output->reconnect_stop_event, msec) == ETIMEDOUT;
}

bool obs_output_reconnect_thread_capture_ending(const obs_output_t *output);
bool obs_output_reconnect_thread_capture_ending(const obs_output_t *output)
{
	return obs_output_data_capture_ending(output);
}

/* The original ignores the result. */
void obs_output_reconnect_thread_actual_start(obs_output_t *output);
void obs_output_reconnect_thread_actual_start(obs_output_t *output)
{
	obs_output_actual_start(output);
}

/* A stop came: reconnect_stop_event is set. */
bool obs_output_reconnect_thread_stop_requested(obs_output_t *output);
bool obs_output_reconnect_thread_stop_requested(obs_output_t *output)
{
	return os_event_try(output->reconnect_stop_event) != EAGAIN;
}

void obs_output_reconnect_thread_clear_reconnecting(obs_output_t *output);
void obs_output_reconnect_thread_clear_reconnecting(obs_output_t *output)
{
	os_atomic_set_bool(&output->reconnecting, false);
}
