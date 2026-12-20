#include "plugins/obs-filters/build/obs-filters-dsp-c-reference.pch.h"

/* The C backend's obs_filters_gain_apply: the loop gain_filter_audio ran
 * before the Rust port (#7368). */
void obs_filters_gain_apply(uint8_t *const *data, size_t channels, uint32_t frames, float multiple)
{
	if (multiple == 1.0f)
		return;

	for (size_t c = 0; c < channels; c++) {
		float *dst = (float *)data[c];
		if (dst) {
			for (size_t i = 0; i < frames; i++) {
				dst[i] *= multiple;
			}
		}
	}
}
