#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_reconnect_thread_run(), which the
 * reconnect_thread() forwarder of obs-output-reconnect-thread-fields.c.h runs
 * on the reconnect thread: the original static reconnect_thread() of
 * obs-output-reconnect-thread.c.h, later in the same group (#6944). The
 * hybrid's is the Rust one. */
static void *reconnect_thread(void *param);
void obs_output_reconnect_thread_run(struct obs_output *output);

void obs_output_reconnect_thread_run(struct obs_output *output)
{
	reconnect_thread(output);
}
