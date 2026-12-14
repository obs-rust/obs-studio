#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust start_raw_audio() and stop_raw_audio()
 * (#6812), a raw output's audio mix connections: the plugin's raw_audio2,
 * raw_audio and raw_audio_monitoring tests, the mixer mask, the core's
 * monitoring mix test, and each connect and disconnect with its mix,
 * conversion, callback and output. Rust decides which run, on which mix
 * and in which order. Hidden in libobs: not EXPORT.
 *
 * start_raw_audio() and stop_raw_audio() are static in obs-output.c.h's
 * unity group, where hook_data_capture() and end_data_capture_thread()
 * call them: the inline forwarders below keep those names, on the hybrid's
 * Rust bodies or the C reference's originals
 * (libobs.ported-output-start-stop-raw-audio). The connects and
 * disconnects name default_raw_audio_callback() and
 * raw_audio_monitoring_callback() of this group, the forwarders with one
 * address each, so every disconnect matches its connect. */

static inline size_t get_first_mixer(const obs_output_t *output);
static inline struct audio_convert_info *get_audio_conversion(struct obs_output *output);

void obs_output_start_raw_audio(struct obs_output *output);
void obs_output_stop_raw_audio(struct obs_output *output);

static inline void start_raw_audio(obs_output_t *output)
{
	obs_output_start_raw_audio(output);
}

static inline void stop_raw_audio(obs_output_t *output)
{
	obs_output_stop_raw_audio(output);
}

bool obs_output_start_stop_raw_audio_has_raw_audio2(const struct obs_output *output);
bool obs_output_start_stop_raw_audio_has_raw_audio2(const struct obs_output *output)
{
	return output->info.raw_audio2 != NULL;
}

bool obs_output_start_stop_raw_audio_has_raw_audio(const struct obs_output *output);
bool obs_output_start_stop_raw_audio_has_raw_audio(const struct obs_output *output)
{
	return output->info.raw_audio != NULL;
}

bool obs_output_start_stop_raw_audio_has_raw_audio_monitoring(const struct obs_output *output);
bool obs_output_start_stop_raw_audio_has_raw_audio_monitoring(const struct obs_output *output)
{
	return output->info.raw_audio_monitoring != NULL;
}

size_t obs_output_start_stop_raw_audio_mixer_mask(const struct obs_output *output);
size_t obs_output_start_stop_raw_audio_mixer_mask(const struct obs_output *output)
{
	return output->mixer_mask;
}

bool obs_output_start_stop_raw_audio_has_monitoring_mix(void);
bool obs_output_start_stop_raw_audio_has_monitoring_mix(void)
{
	return obs->audio.monitoring_mix != NULL;
}

void obs_output_start_stop_raw_audio_connect(struct obs_output *output, size_t mix_idx);
void obs_output_start_stop_raw_audio_connect(struct obs_output *output, size_t mix_idx)
{
	audio_output_connect(output->audio, mix_idx, get_audio_conversion(output), default_raw_audio_callback, output);
}

void obs_output_start_stop_raw_audio_disconnect(struct obs_output *output, size_t mix_idx);
void obs_output_start_stop_raw_audio_disconnect(struct obs_output *output, size_t mix_idx)
{
	audio_output_disconnect(output->audio, mix_idx, default_raw_audio_callback, output);
}

void obs_output_start_stop_raw_audio_monitoring_connect(struct obs_output *output);
void obs_output_start_stop_raw_audio_monitoring_connect(struct obs_output *output)
{
	monitoring_mix_output_connect(obs->audio.monitoring_mix, raw_audio_monitoring_callback, output);
}

void obs_output_start_stop_raw_audio_monitoring_disconnect(struct obs_output *output);
void obs_output_start_stop_raw_audio_monitoring_disconnect(struct obs_output *output)
{
	monitoring_mix_output_disconnect(obs->audio.monitoring_mix, raw_audio_monitoring_callback, output);
}

/* For the C reference's original in its isolated group
 * (obs-output-start-stop-raw-audio-support.c.h): this group's helpers. */
size_t obs_output_start_stop_raw_audio_first_mixer(const struct obs_output *output);
size_t obs_output_start_stop_raw_audio_first_mixer(const struct obs_output *output)
{
	return get_first_mixer(output);
}

struct audio_convert_info *obs_output_start_stop_raw_audio_conversion(struct obs_output *output);
struct audio_convert_info *obs_output_start_stop_raw_audio_conversion(struct obs_output *output)
{
	return get_audio_conversion(output);
}
