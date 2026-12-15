#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_hook_data_capture(), which
 * obs_output_begin_data_capture() reaches through the forwarder of
 * obs-output-hook-data-capture-fields.c.h: the original static
 * hook_data_capture() of obs-output-hook-data-capture.c.h, later in the same
 * group (#6917). The hybrid's is the Rust one. It first binds the core
 * group's callback addresses on this thread
 * (obs-output-hook-data-capture-support.c.h). */
static inline void hook_data_capture_bind_callbacks(void);
static void hook_data_capture(struct obs_output *output);
void obs_output_hook_data_capture(struct obs_output *output);

void obs_output_hook_data_capture(struct obs_output *output)
{
	hook_data_capture_bind_callbacks();
	hook_data_capture(output);
}
