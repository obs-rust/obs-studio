/* The original obs-filters noise gate callback
 * (legacy/obs-filters-noise-gate.h) on caller-owned planes and state, so
 * Tier 3 compares it with the Rust loop; and the layout of the two structs
 * the C passes to Rust. */
#include <math.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "obs.h"
#include "../../../plugins/obs-filters/filters-dsp.h"
#include "../legacy/obs-filters-noise-gate.h"

void oracle_noise_gate_filter_audio(uint8_t *data[MAX_AV_PLANES], size_t channels, uint32_t frames,
				    const struct obs_filters_noise_gate_params *params,
				    struct obs_filters_noise_gate_state *state);
void oracle_noise_gate_filter_audio(uint8_t *data[MAX_AV_PLANES], size_t channels, uint32_t frames,
				    const struct obs_filters_noise_gate_params *params,
				    struct obs_filters_noise_gate_state *state)
{
	struct noise_gate_data ng = {
		.sample_rate_i = params->sample_rate_i,
		.channels = channels,
		.open_threshold = params->open_threshold,
		.close_threshold = params->close_threshold,
		.decay_rate = params->decay_rate,
		.attack_rate = params->attack_rate,
		.release_rate = params->release_rate,
		.hold_time = params->hold_time,
		.is_open = state->is_open,
		.attenuation = state->attenuation,
		.level = state->level,
		.held_time = state->held_time,
	};
	struct obs_audio_data audio = {0};
	for (size_t c = 0; c < MAX_AV_PLANES; c++)
		audio.data[c] = data[c];
	audio.frames = frames;
	noise_gate_filter_audio(&ng, &audio);
	state->is_open = ng.is_open;
	state->attenuation = ng.attenuation;
	state->level = ng.level;
	state->held_time = ng.held_time;
}

/* Size, alignment and field offsets: the parameters, then the state. */
void oracle_noise_gate_layout(size_t *layout);
void oracle_noise_gate_layout(size_t *layout)
{
	const size_t values[] = {
		sizeof(struct obs_filters_noise_gate_params),
		_Alignof(struct obs_filters_noise_gate_params),
		offsetof(struct obs_filters_noise_gate_params, open_threshold),
		offsetof(struct obs_filters_noise_gate_params, close_threshold),
		offsetof(struct obs_filters_noise_gate_params, decay_rate),
		offsetof(struct obs_filters_noise_gate_params, attack_rate),
		offsetof(struct obs_filters_noise_gate_params, release_rate),
		offsetof(struct obs_filters_noise_gate_params, hold_time),
		offsetof(struct obs_filters_noise_gate_params, sample_rate_i),
		sizeof(struct obs_filters_noise_gate_state),
		_Alignof(struct obs_filters_noise_gate_state),
		offsetof(struct obs_filters_noise_gate_state, is_open),
		offsetof(struct obs_filters_noise_gate_state, attenuation),
		offsetof(struct obs_filters_noise_gate_state, level),
		offsetof(struct obs_filters_noise_gate_state, held_time),
	};
	memcpy(layout, values, sizeof(values));
}
