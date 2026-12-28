/* The original obs-filters invert polarity callback
 * (legacy/obs-filters-invert-polarity.h), driven on caller-owned planes so
 * Tier 3 compares it with the Rust loop. */
#include <stddef.h>
#include <stdint.h>
#include "obs.h"
#include "../legacy/obs-filters-invert-polarity.h"

void oracle_invert_polarity_filter_audio(uint8_t *data[MAX_AV_PLANES], uint32_t frames);
void oracle_invert_polarity_filter_audio(uint8_t *data[MAX_AV_PLANES], uint32_t frames)
{
	struct obs_audio_data audio = {0};
	for (size_t c = 0; c < MAX_AV_PLANES; c++)
		audio.data[c] = data[c];
	audio.frames = frames;
	invert_polarity_filter_audio(NULL, &audio);
}
