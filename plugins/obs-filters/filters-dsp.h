/* The device-independent obs-filters DSP the Rust port owns (Phase 7, #7368
 * and #7696). The hybrid build links rust/obs-filters-plugin for these; the C
 * backend links the C reference (filters-dsp-c-reference.c.h). The filter
 * callbacks that call them stay C. */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The gain filter's sample loop: multiply each of the first `channels`
 * planes of `data` (struct obs_audio_data::data) that is not NULL by
 * `multiple`, `frames` floats each. A gain of exactly 1.0f does nothing. */
void obs_filters_gain_apply(uint8_t *const *data, size_t channels, uint32_t frames, float multiple);

/* The invert polarity filter's sample loop: multiply the planes of `data` by
 * -1, `frames` floats each, up to the first one that is NULL. */
void obs_filters_invert_polarity(uint8_t *const *data, uint32_t frames);

/* The envelope of the limiter and the compressor: write the level of the loudest of the first
 * `channels` planes that are not NULL to `envelope_buf`, `frames` floats, and
 * return its maximum. `envelope` is the state between buffers. */
float obs_filters_limiter_analyze(uint8_t *const *data, size_t channels, uint32_t frames, float attack_gain,
				  float release_gain, float *envelope, float *envelope_buf);

/* The gain of the limiter and the compressor: scale the first `channels` planes that are not NULL by
 * what `envelope_buf` asks for over `threshold` (dB), times `output_gain`. A
 * `slope` of 1 is the limiter, 0 is no compression. */
void obs_filters_limiter_compress(uint8_t *const *data, size_t channels, uint32_t frames, const float *envelope_buf,
				  float threshold, float slope, float output_gain);

/* The noise gate's settings, as noise_gate_update() derives them. Thresholds
 * are linear, rates are per frame, times are in seconds. */
struct obs_filters_noise_gate_params {
	float open_threshold;
	float close_threshold;
	float decay_rate;
	float attack_rate;
	float release_rate;
	float hold_time;
	float sample_rate_i;
};

/* What the noise gate carries from one buffer to the next. */
struct obs_filters_noise_gate_state {
	bool is_open;
	float attenuation;
	float level;
	float held_time;
};

/* The noise gate's sample loop: open and close the gate by the loudest of the
 * first `channels` planes, none of them NULL, and scale all of them by its
 * attenuation, `frames` floats each. */
void obs_filters_noise_gate_apply(uint8_t *const *data, size_t channels, uint32_t frames,
				  const struct obs_filters_noise_gate_params *params,
				  struct obs_filters_noise_gate_state *state);

/* The settings of the expander and the upward compressor, as
 * expander_update() derives them. `threshold` and `knee` are in dB, the
 * coefficients are per sample, and each inverse is 1 minus its coefficient.
 * `detector` is 0 for RMS, 2 for peak, anything else for silence. */
struct obs_filters_expander_params {
	float threshold;
	float slope;
	float attack_gain;
	float inv_attack_gain;
	float release_gain;
	float inv_release_gain;
	float output_gain;
	float knee;
	float rmscoef;
	int32_t detector;
	bool is_upwcomp;
};

/* The sample loop of the expander and the upward compressor on the first
 * `channels` planes that are not NULL, `frames` floats each. `runave`,
 * `envelope` and `gain_db` hold one value per channel between buffers. */
void obs_filters_expander_apply(uint8_t *const *data, size_t channels, uint32_t frames,
				const struct obs_filters_expander_params *params, float *runave, float *envelope,
				float *gain_db);

/* The exact gain of one sample of that loop, for a linear `envelope`: scale
 * `sample` and return the new gain in dB. `prev_gain` is the one before. */
float obs_filters_expander_sample(float *sample, float envelope, float prev_gain,
				  const struct obs_filters_expander_params *params);

/* The noise suppression's conversions for Speex: `frames` samples to 16 bit,
 * limited to -1..1, and back. */
void obs_filters_noise_suppress_to_i16(const float *src, int16_t *dst, size_t frames);
void obs_filters_noise_suppress_from_i16(const int16_t *src, float *dst, size_t frames);

/* The noise suppression's copy to and from RNNoise: the last `dst_frames` of
 * the `src_frames` samples of `src`, times `scale`. If `src` has fewer, `dst`
 * starts with zeros. */
void obs_filters_noise_suppress_copy_last(const float *src, size_t src_frames, float *dst, size_t dst_frames,
					  float scale);

#ifdef __cplusplus
}
#endif
