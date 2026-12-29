/* SPDX-License-Identifier: GPL-2.0-or-later */
#include "plugins/obs-filters/eq-filter.c.h"

const char *obs_module_text(const char *text)
{
	return text;
}

#define FRAMES 256

static bool check_recovery(float invalid)
{
	struct eq_data actual = {
		.channels = 2,
		.lf = 2.0f * sinf((float)(M_PI * 800.0 / 48000.0)),
		.hf = 2.0f * sinf((float)(M_PI * 5000.0 / 48000.0)),
		.low_gain = 1.5f,
		.mid_gain = 0.75f,
		.high_gain = 1.25f,
	};
	struct eq_data control = actual;
	float samples[2][FRAMES];
	float expected[2][FRAMES];
	struct obs_audio_data audio = {
		.frames = FRAMES,
		.data = {(uint8_t *)samples[0], (uint8_t *)samples[1]},
	};
	struct obs_audio_data reference = {
		.frames = FRAMES,
		.data = {(uint8_t *)expected[0], (uint8_t *)expected[1]},
	};

	bool ok = true;
	/* The control stream replaces only the invalid sample with silence. */
	for (size_t block = 0; block < 2; block++) {
		for (size_t i = 0; i < FRAMES; i++) {
			float t = (float)(block * FRAMES + i) / 48000.0f;
			expected[0][i] = sinf(2.0f * (float)M_PI * 440.0f * t);
			expected[1][i] = sinf(2.0f * (float)M_PI * 880.0f * t);
		}
		if (block == 0)
			expected[0][FRAMES - 1] = 0.0f;
		memcpy(samples, expected, sizeof(samples));
		if (block == 0)
			samples[0][FRAMES - 1] = invalid;

		eq_filter_audio(&actual, &audio);
		eq_filter_audio(&control, &reference);
		if (memcmp(samples[1], expected[1], sizeof(samples[1])) != 0) {
			fprintf(stderr, "Other channel changed in block %zu\n", block);
			return false;
		}
		if (memcmp(samples[0], expected[0], sizeof(samples[0])) != 0) {
			fprintf(stderr, "EQ output differs for %g in block %zu\n", (double)invalid, block);
			ok = false;
		}
	}
	return ok;
}

int main(void)
{
	const float invalid[] = {NAN, INFINITY, -INFINITY};
	int failures = 0;
	for (size_t i = 0; i < sizeof(invalid) / sizeof(invalid[0]); i++)
		if (!check_recovery(invalid[i]))
			failures++;
	return failures;
}
