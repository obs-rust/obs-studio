#include "libobs/build/libobs.pch.h"

/* The C reference's owner of the reconnect threads: the start routine and the
 * two waits. The hybrid's is Rust (#7705, rust/obs-output/src/ffi/
 * output_threads.rs), which joins every thread. Moved out of
 * obs-output-reconnect-thread-fields.c.h. */

/* Defined in obs-output-reconnect-thread-entry.c.h. */
void obs_output_reconnect_thread_run(struct obs_output *output);

/* The output whose reconnect thread the calling thread is, or NULL. */
static THREAD_LOCAL const struct obs_output *reconnect_thread_output = NULL;

/* The thread that the original output_reconnect() creates, through
 * obs-output-reconnect-attempt-support.c.h. The last access to the output on
 * this thread is the count: the thread has detached itself and only this
 * count keeps a destroy from freeing the output under it (#7015). */
void *obs_output_reconnect_attempt_thread(void *param);
void *obs_output_reconnect_attempt_thread(void *param)
{
	struct obs_output *output = param;

	reconnect_thread_output = output;
	obs_output_reconnect_thread_run(output);
	os_atomic_dec_long(&output->reconnect_threads_running);
	return NULL;
}

/* For a stop, once it signalled the stop event: waits until the current
 * reconnect thread, the one that reconnect_thread_active is about, cleared
 * that flag; after that it only detaches itself. Not a join: the thread can
 * clear the flag before the stop looks at it, and a thread that left itself
 * to that join was then never released (#7653). It does not wait for an older
 * thread, whose failed attempt started the current one: that one may be about
 * to send "reconnect", and a handler of that signal, which runs under the
 * signal's lock, may be what stops the output here. obs_output_destroy()
 * waits for the older ones. On the current thread itself there is nothing to
 * wait for.
 *
 * The flag alone is not enough: w32-pthreads stores output->reconnect_thread
 * only after the thread runs, so a thread that ends at once can take itself
 * for an older one and leave the flag set. Without another thread that counts
 * as running, nothing is left to wait for. */
void obs_output_reconnect_thread_wait_current(obs_output_t *output);
void obs_output_reconnect_thread_wait_current(obs_output_t *output)
{
	if (reconnect_thread_output == output && pthread_equal(output->reconnect_thread, pthread_self()))
		return;

	const long self = reconnect_thread_output == output ? 1 : 0;

	while (os_atomic_load_bool(&output->reconnect_thread_active) &&
	       os_atomic_load_long(&output->reconnect_threads_running) > self)
		os_sleep_ms(1);
}

/* For obs_output_destroy(): waits until no reconnect thread runs against the
 * output. A stop waits for the current thread only, and one that reconnected
 * still finishes its start and its tail. On a reconnect thread itself (a
 * plugin's start that releases the last reference), that thread is the one
 * not to wait for. */
void obs_output_reconnect_thread_wait_running(obs_output_t *output);
void obs_output_reconnect_thread_wait_running(obs_output_t *output)
{
	long self = pthread_equal(output->reconnect_thread, pthread_self()) ? 1 : 0;

	while (os_atomic_load_long(&output->reconnect_threads_running) > self)
		os_sleep_ms(1);
}

/* For obs_shutdown(), as obs_output_destroy() waits. */
void obs_output_destroy_entry_wait_stop_done(obs_output_t *output);
void obs_output_destroy_entry_wait_stop_done(obs_output_t *output)
{
	while (os_atomic_load_long(&output->stop_state))
		os_sleep_ms(1);
	obs_output_reconnect_thread_wait_running(output);
}
