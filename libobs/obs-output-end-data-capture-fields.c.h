#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_end_data_capture_internal() (#6248). The
 * Rust core runs them in the original's order and decides the route; C keeps
 * the NULL check and its diagnostic, every atomic, the flags, the stop
 * parameters and the "stop" signal, the stopping event, the frame log, the
 * joins, both threads and the warning, so no layout is mirrored. The C
 * reference's original (libobs.ported-output-end-data-capture) reaches the
 * unity-local helpers of obs-output.c.h through these entries. */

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

/* The Rust obs_output_end_data_capture_internal(); the hybrid's own, hidden
 * from libobs's ABI. The C reference defines it in
 * obs-output-end-data-capture-entry.c.h over the original. */
void obs_output_end_data_capture_with_signal(obs_output_t *output, bool signal);

/* The Rust EndThread: a created end-capture thread that is not in the
 * output's fields yet, or was taken out of them to be joined (#7903). */
struct end_thread {
	union {
		pthread_t thread;
		size_t room[2];
	} u;
};
_Static_assert(sizeof(struct end_thread) == 2 * sizeof(size_t), "EndThread has room for a pthread_t");

bool obs_output_end_data_capture_entry_valid(const obs_output_t *output, const char *func);
void obs_output_end_data_capture_entry_clear_starting(obs_output_t *output);
bool obs_output_end_data_capture_entry_active(const obs_output_t *output);
bool obs_output_end_data_capture_entry_data_active(obs_output_t *output);
uint32_t obs_output_end_data_capture_entry_flags(const obs_output_t *output);
bool obs_output_end_data_capture_entry_data_capture_ending(const obs_output_t *output);
void obs_output_end_data_capture_entry_stop_params(obs_output_t *output, struct calldata *params);
void obs_output_end_data_capture_entry_join_end_thread(obs_output_t *output);
void obs_output_end_data_capture_entry_set_end_thread_active(obs_output_t *output, bool value);
int obs_output_end_data_capture_entry_create_shutdown_thread(obs_output_t *output, struct end_thread *thread);
void obs_output_end_data_capture_entry_store_end_thread(obs_output_t *output, const struct end_thread *thread);
bool obs_output_end_data_capture_entry_take_end_thread(obs_output_t *output, struct end_thread *thread);
void obs_output_end_data_capture_entry_join_taken(const struct end_thread *thread);
void obs_output_end_data_capture_entry_signal_stop(obs_output_t *output, struct calldata *params);
void obs_output_end_data_capture_entry_reset_stop_code(obs_output_t *output);
void obs_output_end_data_capture_entry_signal_stopping(obs_output_t *output);
bool obs_output_end_data_capture_entry_delay_active(const obs_output_t *output);
void obs_output_end_data_capture_entry_clear_delay_capturing(obs_output_t *output);
long obs_output_end_data_capture_entry_delay_restart_refs(obs_output_t *output);
void obs_output_end_data_capture_entry_clear_delay_active(obs_output_t *output);
bool obs_output_end_data_capture_entry_clear_data_active(obs_output_t *output);
void obs_output_end_data_capture_entry_log_frame_info(obs_output_t *output);
int obs_output_end_data_capture_entry_create_end_thread(obs_output_t *output, struct end_thread *thread);
void obs_output_end_data_capture_entry_warn_end_thread_failed(obs_output_t *output);
void obs_output_end_data_capture_entry_run_end_thread(obs_output_t *output);
void obs_output_end_data_capture_entry_run_shutdown_thread(obs_output_t *output);

/* obs_output_signal_stop() ends a capture for a reconnect through it. */
static void obs_output_end_data_capture_internal(obs_output_t *output, bool signal)
{
	obs_output_end_data_capture_with_signal(output, signal);
}

/* obs_output_valid() names its argument: the parameter stays `output`. */
bool obs_output_end_data_capture_entry_valid(const obs_output_t *output, const char *func)
{
	return obs_output_valid(output, func);
}

void obs_output_end_data_capture_entry_clear_starting(obs_output_t *output)
{
	os_atomic_set_bool(&output->starting, false);
}

bool obs_output_end_data_capture_entry_active(const obs_output_t *output)
{
	return active(output);
}

bool obs_output_end_data_capture_entry_data_active(obs_output_t *output)
{
	return data_active(output);
}

uint32_t obs_output_end_data_capture_entry_flags(const obs_output_t *output)
{
	return output->info.flags;
}

bool obs_output_end_data_capture_entry_data_capture_ending(const obs_output_t *output)
{
	return data_capture_ending(output);
}

void obs_output_end_data_capture_entry_stop_params(obs_output_t *output, struct calldata *params)
{
	stop_params_init(output, params);
}

void obs_output_end_data_capture_entry_join_end_thread(obs_output_t *output)
{
	join_end_data_capture_thread(output);
}

void obs_output_end_data_capture_entry_set_end_thread_active(obs_output_t *output, bool value)
{
	os_atomic_set_bool(&output->end_data_capture_thread_active, value);
}

int obs_output_end_data_capture_entry_create_shutdown_thread(obs_output_t *output, struct end_thread *thread)
{
	return pthread_create(&thread->u.thread, NULL, shutdown_unstarted_encoders_thread, output);
}

void obs_output_end_data_capture_entry_store_end_thread(obs_output_t *output, const struct end_thread *thread)
{
	output->end_data_capture_thread = thread->u.thread;
	os_atomic_set_bool(&output->end_data_capture_thread_joinable, true);
}

bool obs_output_end_data_capture_entry_take_end_thread(obs_output_t *output, struct end_thread *thread)
{
	if (!os_atomic_exchange_bool(&output->end_data_capture_thread_joinable, false))
		return false;
	thread->u.thread = output->end_data_capture_thread;
	return true;
}

void obs_output_end_data_capture_entry_join_taken(const struct end_thread *thread)
{
	pthread_join(thread->u.thread, NULL);
}

void obs_output_end_data_capture_entry_signal_stop(obs_output_t *output, struct calldata *params)
{
	signal_stop_params(output, params);
}

void obs_output_end_data_capture_entry_reset_stop_code(obs_output_t *output)
{
	output->stop_code = OBS_OUTPUT_SUCCESS;
}

void obs_output_end_data_capture_entry_signal_stopping(obs_output_t *output)
{
	os_event_signal(output->stopping_event);
}

bool obs_output_end_data_capture_entry_delay_active(const obs_output_t *output)
{
	return delay_active(output);
}

void obs_output_end_data_capture_entry_clear_delay_capturing(obs_output_t *output)
{
	os_atomic_set_bool(&output->delay_capturing, false);
}

long obs_output_end_data_capture_entry_delay_restart_refs(obs_output_t *output)
{
	return os_atomic_load_long(&output->delay_restart_refs);
}

void obs_output_end_data_capture_entry_clear_delay_active(obs_output_t *output)
{
	os_atomic_set_bool(&output->delay_active, false);
}

bool obs_output_end_data_capture_entry_clear_data_active(obs_output_t *output)
{
	return os_atomic_exchange_bool(&output->data_active, false);
}

void obs_output_end_data_capture_entry_log_frame_info(obs_output_t *output)
{
	log_frame_info(output);
}

int obs_output_end_data_capture_entry_create_end_thread(obs_output_t *output, struct end_thread *thread)
{
	return pthread_create(&thread->u.thread, NULL, end_data_capture_thread, output);
}

void obs_output_end_data_capture_entry_warn_end_thread_failed(obs_output_t *output)
{
	blog(LOG_WARNING,
	     "Failed to create end_data_capture_thread "
	     "for output '%s'!",
	     output->context.name);
}

void obs_output_end_data_capture_entry_run_end_thread(obs_output_t *output)
{
	end_data_capture_thread(output);
}

/* For the C reference's original, whose thread start names it. */
void obs_output_end_data_capture_entry_run_shutdown_thread(obs_output_t *output)
{
	shutdown_unstarted_encoders_thread(output);
}
