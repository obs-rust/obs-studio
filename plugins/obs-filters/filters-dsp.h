/* The device-independent obs-filters DSP the Rust port owns (Phase 7, #7368
 * and #7696). The hybrid build links rust/obs-filters-plugin for these; the C
 * backend links the C reference (filters-dsp-c-reference.c.h). The filter
 * callbacks that call them stay C. */

#pragma once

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

/* The limiter's envelope: write the level of the loudest of the first
 * `channels` planes that are not NULL to `envelope_buf`, `frames` floats, and
 * return its maximum. `envelope` is the state between buffers. */
float obs_filters_limiter_analyze(uint8_t *const *data, size_t channels, uint32_t frames, float attack_gain,
				  float release_gain, float *envelope, float *envelope_buf);

/* The limiter's gain: scale the first `channels` planes that are not NULL by
 * what `envelope_buf` asks for over `threshold` (dB), times `output_gain`. */
void obs_filters_limiter_compress(uint8_t *const *data, size_t channels, uint32_t frames, const float *envelope_buf,
				  float threshold, float slope, float output_gain);

#ifdef __cplusplus
}
#endif
