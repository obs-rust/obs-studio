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

#ifdef __cplusplus
}
#endif
