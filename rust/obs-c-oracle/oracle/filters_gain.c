/* The original obs-filters gain callback (legacy/obs-filters-gain-filter-audio.h),
 * driven on caller-owned planes so Tier 3 compares it with the Rust loop. */
#include <stddef.h>
#include <stdint.h>
#include "obs.h"
#include "../legacy/obs-filters-gain-filter-audio.h"

void oracle_gain_filter_audio(uint8_t *data[MAX_AV_PLANES], size_t channels, uint32_t frames, float multiple);
void oracle_gain_filter_audio(uint8_t *data[MAX_AV_PLANES], size_t channels, uint32_t frames, float multiple)
{
	struct gain_data gf = {.context = NULL, .channels = channels, .multiple = multiple};
	struct obs_audio_data audio = {0};
	for (size_t c = 0; c < MAX_AV_PLANES; c++)
		audio.data[c] = data[c];
	audio.frames = frames;
	gain_filter_audio(&gf, &audio);
}
