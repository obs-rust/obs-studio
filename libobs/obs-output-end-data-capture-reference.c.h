#include "libobs/build/libobs.pch.h"

/* The C reference's data_capture_ending() and join_end_data_capture_thread(),
 * moved out of obs-output.c.h. The hybrid's are Rust (#7903, #7705,
 * rust/obs-output/src/ffi/output_threads.rs), which also keeps the handles of
 * threads that were started at the same time. */
bool obs_output_data_capture_ending(const struct obs_output *output);
bool obs_output_data_capture_ending(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->end_data_capture_thread_active);
}

void obs_output_join_end_threads(struct obs_output *output);
void obs_output_join_end_threads(struct obs_output *output)
{
	if (os_atomic_exchange_bool(&output->end_data_capture_thread_joinable, false))
		pthread_join(output->end_data_capture_thread, NULL);
}

/* The original destroys every output in its last release (#7919). */
void obs_output_wait_left_to_users(void);
void obs_output_wait_left_to_users(void) {}

/* The original does not know which outputs a thread is inside of, and its
 * obs_shutdown() runs from anywhere (#7878). */
bool obs_output_refuse_shutdown_inside(void);
bool obs_output_refuse_shutdown_inside(void)
{
	return false;
}
