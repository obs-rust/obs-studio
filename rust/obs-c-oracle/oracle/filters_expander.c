/* The original obs-filters expander and upward compressor
 * (legacy/obs-filters-expander.h) on caller-owned planes and state. */
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "obs.h"
#include "media-io/audio-math.h"
#include "../../../plugins/obs-filters/filters-dsp.h"
#include "../legacy/obs-filters-expander.h"

void oracle_expander_filter_audio(uint8_t *data[MAX_AV_PLANES], size_t channels, uint32_t frames,
				  const struct obs_filters_expander_params *params, float *runave, float *envelope,
				  float *gain_db);
void oracle_expander_filter_audio(uint8_t *data[MAX_AV_PLANES], size_t channels, uint32_t frames,
				  const struct obs_filters_expander_params *params, float *runave, float *envelope,
				  float *gain_db)
{
	/* Equal sample rates: the callback keeps `rmscoef`. It derives the
	 * inverse coefficients itself. */
	struct expander_data cd = {
		.threshold = params->threshold,
		.attack_gain = params->attack_gain,
		.release_gain = params->release_gain,
		.output_gain = params->output_gain,
		.num_channels = channels,
		.sample_rate = 48000,
		.rmscoef_sample_rate = 48000,
		.rmscoef = params->rmscoef,
		.slope = params->slope,
		.detector = params->detector,
		.is_upwcomp = params->is_upwcomp,
		.knee = params->knee,
	};
	struct obs_audio_data audio = {0};
	for (size_t c = 0; c < channels; c++) {
		audio.data[c] = data[c];
		cd.runave[c] = runave[c];
		cd.envelope[c] = envelope[c];
		cd.gain_db_buf[c] = gain_db[c];
	}
	audio.frames = frames;
	expander_filter_audio(&cd, &audio);
	for (size_t c = 0; c < channels; c++) {
		runave[c] = cd.runave[c];
		envelope[c] = cd.envelope[c];
		gain_db[c] = cd.gain_db_buf[c];
	}
}

float oracle_expander_sample(float *sample, float envelope, float prev_gain,
			     const struct obs_filters_expander_params *params);
float oracle_expander_sample(float *sample, float envelope, float prev_gain,
			     const struct obs_filters_expander_params *params)
{
	float gain_db = 0.0f;
	process_sample(0, sample, &envelope, &gain_db, params->is_upwcomp, prev_gain, params->threshold, params->slope,
		       params->attack_gain, params->inv_attack_gain, params->release_gain, params->inv_release_gain,
		       params->output_gain, params->knee);
	return gain_db;
}

void oracle_expander_layout(size_t *layout);
void oracle_expander_layout(size_t *layout)
{
	const size_t values[] = {
		sizeof(struct obs_filters_expander_params),
		_Alignof(struct obs_filters_expander_params),
		offsetof(struct obs_filters_expander_params, threshold),
		offsetof(struct obs_filters_expander_params, slope),
		offsetof(struct obs_filters_expander_params, attack_gain),
		offsetof(struct obs_filters_expander_params, inv_attack_gain),
		offsetof(struct obs_filters_expander_params, release_gain),
		offsetof(struct obs_filters_expander_params, inv_release_gain),
		offsetof(struct obs_filters_expander_params, output_gain),
		offsetof(struct obs_filters_expander_params, knee),
		offsetof(struct obs_filters_expander_params, rmscoef),
		offsetof(struct obs_filters_expander_params, detector),
		offsetof(struct obs_filters_expander_params, is_upwcomp),
		RMS_DETECT,
		PEAK_DETECT,
	};
	memcpy(layout, values, sizeof(values));
}
