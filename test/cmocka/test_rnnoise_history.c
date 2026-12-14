/* SPDX-License-Identifier: GPL-2.0-or-later */
#include <rnnoise.h>
#include <string.h>

static unsigned calls;
static float count_frame(DenoiseState *state, float *out, const float *in)
{
	++calls;
	return rnnoise_process_frame(state, out, in);
}

#define rnnoise_process_frame count_frame
#include "plugins/obs-filters/noise-suppress-filter.c.h"
#undef rnnoise_process_frame

const char *obs_module_text(const char *text)
{
	return text;
}

static int check_history(bool layout_change)
{
	struct noise_suppress_data ng = {.frames = 480, .channels = 2, .has_mono_src = true};
	float samples[2][480], scratch[2][480], reference[2][480];
	DenoiseState *states[2];
	for (size_t c = 0; c < 2; c++) {
		ng.copy_buffers[c] = samples[c];
		ng.rnn_segment_buffers[c] = scratch[c];
		ng.rnn_states[c] = rnnoise_create(NULL);
		states[c] = rnnoise_create(NULL);
	}

	int failed = 0;
	for (unsigned frame = 0; frame < 48; frame++) {
		/* The channels agree again after the split, but their histories do not. */
		ng.has_mono_src = !(layout_change && frame == 24);
		for (unsigned i = 0; i < 480; i++) {
			int value = (int)((frame * 480 + i) * 7919 % 8191) - 4095;
			samples[0][i] = samples[1][i] = (float)value / 32768.0f;
		}
		if (frame == 24)
			samples[1][479] = 0.875f;

		for (size_t c = 0; c < 2; c++) {
			for (size_t i = 0; i < 480; i++)
				reference[c][i] = samples[c][i] * 32768.0f;
			rnnoise_process_frame(states[c], reference[c], reference[c]);
			for (size_t i = 0; i < 480; i++)
				reference[c][i] /= 32768.0f;
		}
		calls = 0;
		process_rnnoise(&ng);
		if (memcmp(samples, reference, sizeof(samples)) || calls != (frame < 24 ? 1u : 2u)) {
			fprintf(stderr, "frame %u: %u calls, samples %s\n", frame, calls,
				memcmp(samples, reference, sizeof(samples)) ? "differ" : "match");
			failed = 1;
			break;
		}
	}
	for (size_t c = 0; c < 2; c++) {
		rnnoise_destroy(ng.rnn_states[c]);
		rnnoise_destroy(states[c]);
	}
	return failed;
}

int main(void)
{
	return check_history(false) || check_history(true);
}
