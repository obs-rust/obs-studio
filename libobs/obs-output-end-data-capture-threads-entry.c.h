#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_end_data_capture_thread(),
 * obs_output_shutdown_unstarted_encoders() and
 * obs_output_shutdown_unstarted_encoders_thread(), which
 * obs_output_end_data_capture_internal() reaches through the forwarders of
 * obs-output-end-data-capture-threads-fields.c.h: the original static bodies
 * of obs-output-end-data-capture-threads.c.h, later in the same group
 * (#6862). The hybrid's are the Rust ones. The end-capture body first binds
 * the core group's callback addresses on this thread
 * (obs-output-end-data-capture-threads-support.c.h). */
static inline void end_capture_threads_bind_callbacks(void);
static void *end_data_capture_thread(void *data);
static void shutdown_unstarted_encoders(obs_output_t *output);
static void *shutdown_unstarted_encoders_thread(void *data);
void *obs_output_end_data_capture_thread(void *data);
void obs_output_shutdown_unstarted_encoders(obs_output_t *output);
void *obs_output_shutdown_unstarted_encoders_thread(void *data);

void *obs_output_end_data_capture_thread(void *data)
{
	end_capture_threads_bind_callbacks();
	return end_data_capture_thread(data);
}

void obs_output_shutdown_unstarted_encoders(obs_output_t *output)
{
	shutdown_unstarted_encoders(output);
}

void *obs_output_shutdown_unstarted_encoders_thread(void *data)
{
	return shutdown_unstarted_encoders_thread(data);
}
