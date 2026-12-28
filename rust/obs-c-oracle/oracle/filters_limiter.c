/* The original obs-filters limiter (legacy/obs-filters-limiter.h): its two
 * steps on caller-owned planes, so Tier 3 compares each with the Rust one. */
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "obs.h"
#include "media-io/audio-math.h"
#include "util/bmem.h"
#include "../legacy/obs-filters-limiter.h"

float oracle_limiter_analyze(uint8_t *data[MAX_AV_PLANES], size_t channels, uint32_t frames, float attack_gain,
			     float release_gain, float *envelope, float *envelope_buf);
float oracle_limiter_analyze(uint8_t *data[MAX_AV_PLANES], size_t channels, uint32_t frames, float attack_gain,
			     float release_gain, float *envelope, float *envelope_buf)
{
	struct limiter_data cd = {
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
	const float max_env = limiter_analyze_envelope(&cd, samples, frames);
	*envelope = cd.envelope;
	return max_env;
}

void oracle_limiter_compress(uint8_t *data[MAX_AV_PLANES], size_t channels, uint32_t frames, float *envelope_buf,
			     float threshold, float slope, float output_gain);
void oracle_limiter_compress(uint8_t *data[MAX_AV_PLANES], size_t channels, uint32_t frames, float *envelope_buf,
			     float threshold, float slope, float output_gain)
{
	const struct limiter_data cd = {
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
	limiter_process_compression(&cd, samples, frames);
	(void)limiter_filter_audio;
}
