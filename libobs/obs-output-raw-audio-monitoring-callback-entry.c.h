#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_raw_audio_monitoring_callback(), which the
 * monitoring mix reaches through the forwarder of
 * obs-output-raw-audio-monitoring-callback-fields.c.h: the original static
 * raw_audio_monitoring_callback() of
 * obs-output-raw-audio-monitoring-callback.c.h, later in the same group
 * (#6792). The hybrid's is the Rust one. */
static void raw_audio_monitoring_callback(void *param, struct audio_data *in);
void obs_output_raw_audio_monitoring_callback(void *param, struct audio_data *in);

void obs_output_raw_audio_monitoring_callback(void *param, struct audio_data *in)
{
	raw_audio_monitoring_callback(param, in);
}
