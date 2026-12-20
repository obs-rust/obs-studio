/* The device-independent obs-filters DSP the Rust port owns (Phase 7 pilot,
 * #7368). The hybrid build links rust/obs-filters-plugin for these; the C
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

#ifdef __cplusplus
}
#endif
