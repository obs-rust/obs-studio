/* The original obs-filters compressor (legacy/obs-filters-compressor.h): its
 * two steps on caller-owned planes, so Tier 3 compares each with the Rust one,
 * which the limiter runs too. */
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "obs.h"
#include "media-io/audio-math.h"
#include "util/deque.h"
#include "util/threading.h"
#include "../legacy/obs-filters-compressor.h"

float oracle_compressor_analyze(uint8_t *data[MAX_AV_PLANES], size_t channels, uint32_t frames, float attack_gain,
				float release_gain, float *envelope, float *envelope_buf);
float oracle_compressor_analyze(uint8_t *data[MAX_AV_PLANES], size_t channels, uint32_t frames, float attack_gain,
				float release_gain, float *envelope, float *envelope_buf)
{
	struct compressor_data cd = {
		.envelope_buf = envelope_buf,
		.envelope_buf_len = frames,
		.attack_gain = attack_gain,
		.release_gain = release_gain,
		.num_channels = channels,
		.envelope = *envelope,
	};
	float *samples[MAX_AV_PLANES];
	for (size_t c = 0; c < MAX_AV_PLANES; c++)
		samples[c] = (float *)(void *)data[c];
	const float max_env = compressor_analyze_channels(&cd, samples, frames);
	*envelope = cd.envelope;
	return max_env;
}

void oracle_compressor_compress(uint8_t *data[MAX_AV_PLANES], size_t channels, uint32_t frames, float *envelope_buf,
				float threshold, float slope, float output_gain);
void oracle_compressor_compress(uint8_t *data[MAX_AV_PLANES], size_t channels, uint32_t frames, float *envelope_buf,
				float threshold, float slope, float output_gain)
{
	const struct compressor_data cd = {
		.envelope_buf = envelope_buf,
		.envelope_buf_len = frames,
		.threshold = threshold,
		.slope = slope,
		.output_gain = output_gain,
		.num_channels = channels,
	};
	float *samples[MAX_AV_PLANES];
	for (size_t c = 0; c < MAX_AV_PLANES; c++)
		samples[c] = (float *)(void *)data[c];
	process_compression(&cd, samples, frames);
}
