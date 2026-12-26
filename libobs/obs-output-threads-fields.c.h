#include "libobs/build/libobs.pch.h"

/* Where the fields are that obs-output's Rust thread owner uses (#7705,
 * rust/obs-output/src/ffi/output_threads.rs): the slot of its state, the stop
 * word of an output without a state, and the five copies that the C tests
 * read. Hidden in libobs: not EXPORT. */
struct obs_output_threads_fields {
	void **state;
	volatile long *stop_state;
	volatile long *threads_running;
	volatile bool *thread_active;
	pthread_t *reconnect_thread;
	volatile bool *end_thread_active;
	volatile bool *end_thread_joinable;
};

void obs_output_threads_fields(obs_output_t *output, struct obs_output_threads_fields *fields);
void obs_output_threads_fields(obs_output_t *output, struct obs_output_threads_fields *fields)
{
	fields->state = &output->state;
	fields->stop_state = &output->stop_state;
	fields->threads_running = &output->reconnect_threads_running;
	fields->thread_active = &output->reconnect_thread_active;
	fields->reconnect_thread = &output->reconnect_thread;
	fields->end_thread_active = &output->end_data_capture_thread_active;
	fields->end_thread_joinable = &output->end_data_capture_thread_joinable;
}
