#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust reconnect_thread() (#6944), the thread
 * output_reconnect() starts for each reconnect attempt: the retry delay, the
 * waits on the stop event, the capture still ending, the start, the
 * reconnecting flag, the thread identity and flag, and the detach. Rust
 * decides which run and in which order. Hidden in libobs: not EXPORT.
 *
 * reconnect_thread() stays the pthread start routine of obs-output.c.h's
 * unity group, which output_reconnect()'s adapter creates: it forwards to
 * obs_output_reconnect_thread_run(), the hybrid's Rust body or the C
 * reference's original (libobs.ported-output-reconnect-thread). */

void obs_output_reconnect_thread_run(struct obs_output *output);

/* Defined in obs-output.c.h. */
static inline bool data_capture_ending(const struct obs_output *output);

/* The last access to the output on this thread: after a reconnect the thread
 * has detached itself and only this count keeps a destroy from freeing the
 * output under it (#7015). */
static inline void *reconnect_thread(void *param)
{
	struct obs_output *output = param;

	obs_output_reconnect_thread_run(output);
	os_atomic_dec_long(&output->reconnect_threads_running);
	return NULL;
}

/* For obs_output_destroy(): waits until no reconnect thread runs against the
 * output. A stop joins a thread that waits to reconnect, but one that
 * reconnected is detached and still finishes its start and its tail. On a
 * reconnect thread itself (a plugin's start that releases the last
 * reference), that thread is the one not to wait for. */
void obs_output_reconnect_thread_wait_running(obs_output_t *output);
void obs_output_reconnect_thread_wait_running(obs_output_t *output)
{
	long self = pthread_equal(output->reconnect_thread, pthread_self()) ? 1 : 0;

	while (os_atomic_load_long(&output->reconnect_threads_running) > self)
		os_sleep_ms(1);
}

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
	return data_capture_ending(output);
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

/* output->reconnect_thread still names the calling thread (#6503). */
bool obs_output_reconnect_thread_is_current(const obs_output_t *output);
bool obs_output_reconnect_thread_is_current(const obs_output_t *output)
{
	return pthread_equal(output->reconnect_thread, pthread_self());
}

void obs_output_reconnect_thread_clear_thread_active(obs_output_t *output);
void obs_output_reconnect_thread_clear_thread_active(obs_output_t *output)
{
	os_atomic_set_bool(&output->reconnect_thread_active, false);
}

/* The calling thread detaches itself, never output->reconnect_thread (#6503). */
void obs_output_reconnect_thread_detach_self(void);
void obs_output_reconnect_thread_detach_self(void)
{
	pthread_detach(pthread_self());
}
