#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h's group that the original
 * start_raw_audio() and stop_raw_audio() call, for the C reference's
 * isolated group libobs.ported-output-start-stop-raw-audio (#6812).
 * get_first_mixer() and get_audio_conversion() forward to the live
 * adapters of obs-output-start-stop-raw-audio-fields.c.h in
 * libobs.core-output, which call the helpers themselves. The two
 * callbacks forward to the same entries as the core group's forwarders;
 * both originals live in this group, so each disconnect names the address
 * its connect did. */
size_t obs_output_start_stop_raw_audio_first_mixer(const struct obs_output *output);
struct audio_convert_info *obs_output_start_stop_raw_audio_conversion(struct obs_output *output);
void obs_output_raw_audio_callback(void *param, size_t mix_idx, struct audio_data *in);
void obs_output_raw_audio_monitoring_callback(void *param, struct audio_data *in);

static inline size_t get_first_mixer(const obs_output_t *output)
{
	return obs_output_start_stop_raw_audio_first_mixer(output);
}

static inline struct audio_convert_info *get_audio_conversion(struct obs_output *output)
{
	return obs_output_start_stop_raw_audio_conversion(output);
}

static inline void default_raw_audio_callback(void *param, size_t mix_idx, struct audio_data *in)
{
	obs_output_raw_audio_callback(param, mix_idx, in);
}

static inline void raw_audio_monitoring_callback(void *param, struct audio_data *in)
{
	obs_output_raw_audio_monitoring_callback(param, in);
}
