#include "libobs/build/libobs.pch.h"

/* A raw output's audio mix connections: start_raw_audio() connects
 * default_raw_audio_callback() to each mix it records (and
 * raw_audio_monitoring_callback() to the monitoring mix), and
 * stop_raw_audio() disconnects the same ones (#6812). Moved verbatim out
 * of obs-output.c.h. */

static inline size_t get_first_mixer(const obs_output_t *output);
static inline struct audio_convert_info *get_audio_conversion(struct obs_output *output);

static inline void start_raw_audio(obs_output_t *output)
{
	if (output->info.raw_audio2) {
		for (int idx = 0; idx < MAX_AUDIO_MIXES; idx++) {
			if (obs_output_raw_audio_mix_on(output->mixer_mask, (size_t)idx)) {
				audio_output_connect(output->audio, (size_t)idx, get_audio_conversion(output),
						     default_raw_audio_callback, output);
			}
		}
	} else if (output->info.raw_audio) {
		audio_output_connect(output->audio, get_first_mixer(output), get_audio_conversion(output),
				     default_raw_audio_callback, output);
	}

	if (output->info.raw_audio_monitoring && obs->audio.monitoring_mix) {
		monitoring_mix_output_connect(obs->audio.monitoring_mix, raw_audio_monitoring_callback, output);
	}
}

static inline void stop_raw_audio(obs_output_t *output)
{
	if (output->info.raw_audio2) {
		for (int idx = 0; idx < MAX_AUDIO_MIXES; idx++) {
			if (obs_output_raw_audio_mix_on(output->mixer_mask, (size_t)idx)) {
				audio_output_disconnect(output->audio, (size_t)idx, default_raw_audio_callback, output);
			}
		}
	} else if (output->info.raw_audio) {
		audio_output_disconnect(output->audio, get_first_mixer(output), default_raw_audio_callback, output);
	}

	if (output->info.raw_audio_monitoring && obs->audio.monitoring_mix) {
		monitoring_mix_output_disconnect(obs->audio.monitoring_mix, raw_audio_monitoring_callback, output);
	}
}
