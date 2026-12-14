#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust raw_audio_monitoring_callback() (#6792),
 * the monitoring mix's audio a raw output receives: the packet's frame
 * count, data_active() and the plugin's raw_audio_monitoring. Rust decides
 * which run and in which order. Hidden in libobs: not EXPORT.
 *
 * raw_audio_monitoring_callback() is static in obs-output.c.h's unity
 * group, where start_raw_audio() connects it to the monitoring mix and
 * stop_raw_audio() disconnects it: the inline forwarder below keeps that
 * name (and one address) for both, on the hybrid's Rust body or the C
 * reference's original (libobs.ported-output-raw-audio-monitoring-callback). */

static inline bool data_active(struct obs_output *output);

void obs_output_raw_audio_monitoring_callback(void *param, struct audio_data *in);

static inline void raw_audio_monitoring_callback(void *param, struct audio_data *in)
{
	obs_output_raw_audio_monitoring_callback(param, in);
}

uint32_t obs_output_raw_audio_monitoring_callback_frames(const struct audio_data *in);
uint32_t obs_output_raw_audio_monitoring_callback_frames(const struct audio_data *in)
{
	return in->frames;
}

bool obs_output_raw_audio_monitoring_callback_data_active(struct obs_output *output);
bool obs_output_raw_audio_monitoring_callback_data_active(struct obs_output *output)
{
	return data_active(output);
}

void obs_output_raw_audio_monitoring_callback_deliver(struct obs_output *output, struct audio_data *in);
void obs_output_raw_audio_monitoring_callback_deliver(struct obs_output *output, struct audio_data *in)
{
	output->info.raw_audio_monitoring(output->context.data, in);
}
