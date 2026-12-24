#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust output_reconnect() (#6928), the reconnect
 * attempt obs_output_signal_stop() starts when an output disconnects and
 * may reconnect: the stop event, the reconnect fields and flags, the stop
 * code, the delay flag, the capture end, the thread and its two log lines,
 * and the "reconnect" signal. Rust decides which run and in which order.
 * Hidden in libobs: not EXPORT.
 *
 * output_reconnect() is static in obs-output.c.h's unity group, where
 * obs_output_signal_stop()'s adapter calls it: the forwarder below keeps
 * that name, on the hybrid's Rust body or the C reference's original
 * (libobs.ported-output-reconnect-attempt). The thread is this group's own
 * reconnect_thread(). */

void obs_output_reconnect_attempt(struct obs_output *output, bool was_reconnecting);

static inline void output_reconnect(struct obs_output *output, bool was_reconnecting)
{
	obs_output_reconnect_attempt(output, was_reconnecting);
}

/* Defined later in libobs.core-output. */
static inline bool delay_active(const struct obs_output *output);
static inline void signal_reconnect(struct obs_output *output, uint32_t msec);
static void *reconnect_thread(void *param);

/* A stop asked for while reconnecting: reconnect_stop_event is set. */
bool obs_output_reconnect_attempt_stop_requested(obs_output_t *output);
bool obs_output_reconnect_attempt_stop_requested(obs_output_t *output)
{
	return os_event_try(output->reconnect_stop_event) != EAGAIN;
}

void obs_output_reconnect_attempt_set_reconnecting(obs_output_t *output, bool value);
void obs_output_reconnect_attempt_set_reconnecting(obs_output_t *output, bool value)
{
	os_atomic_set_bool(&output->reconnecting, value);
}

int obs_output_reconnect_attempt_retry_sec(const obs_output_t *output);
int obs_output_reconnect_attempt_retry_sec(const obs_output_t *output)
{
	return output->reconnect_retry_sec;
}

int obs_output_reconnect_attempt_retry_max(const obs_output_t *output);
int obs_output_reconnect_attempt_retry_max(const obs_output_t *output)
{
	return output->reconnect_retry_max;
}

float obs_output_reconnect_attempt_retry_exp(const obs_output_t *output);
float obs_output_reconnect_attempt_retry_exp(const obs_output_t *output)
{
	return output->reconnect_retry_exp;
}

int obs_output_reconnect_attempt_retries(const obs_output_t *output);
int obs_output_reconnect_attempt_retries(const obs_output_t *output)
{
	return output->reconnect_retries;
}

void obs_output_reconnect_attempt_set_retries(obs_output_t *output, int retries);
void obs_output_reconnect_attempt_set_retries(obs_output_t *output, int retries)
{
	output->reconnect_retries = retries;
}

uint32_t obs_output_reconnect_attempt_retry_cur_msec(const obs_output_t *output);
uint32_t obs_output_reconnect_attempt_retry_cur_msec(const obs_output_t *output)
{
	return output->reconnect_retry_cur_msec;
}

void obs_output_reconnect_attempt_set_retry_cur_msec(obs_output_t *output, uint32_t msec);
void obs_output_reconnect_attempt_set_retry_cur_msec(obs_output_t *output, uint32_t msec)
{
	output->reconnect_retry_cur_msec = msec;
}

void obs_output_reconnect_attempt_set_stop_code(obs_output_t *output, int code);
void obs_output_reconnect_attempt_set_stop_code(obs_output_t *output, int code)
{
	output->stop_code = code;
}

bool obs_output_reconnect_attempt_delay_active(const obs_output_t *output);
bool obs_output_reconnect_attempt_delay_active(const obs_output_t *output)
{
	return delay_active(output);
}

void obs_output_reconnect_attempt_clear_delay_active(obs_output_t *output);
void obs_output_reconnect_attempt_clear_delay_active(obs_output_t *output)
{
	os_atomic_set_bool(&output->delay_active, false);
}

void obs_output_reconnect_attempt_end_data_capture(obs_output_t *output);
void obs_output_reconnect_attempt_end_data_capture(obs_output_t *output)
{
	obs_output_end_data_capture(output);
}

void obs_output_reconnect_attempt_reset_stop_event(obs_output_t *output);
void obs_output_reconnect_attempt_reset_stop_event(obs_output_t *output)
{
	os_event_reset(output->reconnect_stop_event);
}

/* Set before the thread exists, and cleared when it could not be created. The
 * thread counts as running for as long as the flag is about it, so a destroy
 * (#7015) and a stop from now on wait for it; a stop waits while the flag is
 * set and the thread counts (#7653). */
void obs_output_reconnect_attempt_set_thread_active(obs_output_t *output, bool value);
void obs_output_reconnect_attempt_set_thread_active(obs_output_t *output, bool value)
{
	if (value)
		os_atomic_inc_long(&output->reconnect_threads_running);
	os_atomic_set_bool(&output->reconnect_thread_active, value);
	if (!value)
		os_atomic_dec_long(&output->reconnect_threads_running);
}

/* reconnect_thread() on a new thread, stored in output->reconnect_thread;
 * pthread_create()'s result. */
int obs_output_reconnect_attempt_create_thread(obs_output_t *output);
int obs_output_reconnect_attempt_create_thread(obs_output_t *output)
{
	return pthread_create(&output->reconnect_thread, NULL, &reconnect_thread, output);
}

void obs_output_reconnect_attempt_log_create_failed(void);
void obs_output_reconnect_attempt_log_create_failed(void)
{
	blog(LOG_WARNING, "Failed to create reconnect thread");
}

/* The "Reconnecting in" line, with the delay read before the thread
 * started (#7014). */
void obs_output_reconnect_attempt_log_reconnecting(obs_output_t *output, uint32_t msec);
void obs_output_reconnect_attempt_log_reconnecting(obs_output_t *output, uint32_t msec)
{
	blog(LOG_INFO, "Output '%s': Reconnecting in %.02f seconds..", output->context.name,
	     (double)(float)(msec / 1000.0));
}

void obs_output_reconnect_attempt_signal_reconnect(obs_output_t *output, uint32_t msec);
void obs_output_reconnect_attempt_signal_reconnect(obs_output_t *output, uint32_t msec)
{
	signal_reconnect(output, msec);
}

/* For the C reference's original in its isolated group
 * (obs-output-reconnect-attempt-support.c.h): this group's
 * reconnect_thread(), run on the thread the original creates. */
void *obs_output_reconnect_attempt_thread(void *param);
void *obs_output_reconnect_attempt_thread(void *param)
{
	return reconnect_thread(param);
}
