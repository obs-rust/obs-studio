#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_log_frame_info(), which the end-capture path
 * reaches through the forwarder of obs-output-log-frame-info-fields.c.h:
 * the original static log_frame_info() of obs-output-log-frame-info.c.h,
 * later in the same group (#6716). The hybrid's is the Rust one. */
static void log_frame_info(struct obs_output *output);
void obs_output_log_frame_info(obs_output_t *output);

void obs_output_log_frame_info(obs_output_t *output)
{
	log_frame_info(output);
}
