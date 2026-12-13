#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_raw_video_callback(), which the video mix
 * reaches through the forwarder of obs-output-raw-video-callback-fields.c.h:
 * the original static default_raw_video_callback() of
 * obs-output-raw-video-callback.c.h, later in the same group (#6734). The
 * hybrid's is the Rust one. */
static void default_raw_video_callback(void *param, struct video_data *frame);
void obs_output_raw_video_callback(void *param, struct video_data *frame);

void obs_output_raw_video_callback(void *param, struct video_data *frame)
{
	default_raw_video_callback(param, frame);
}
