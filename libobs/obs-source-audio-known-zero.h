#pragma once

/* Which of a source's output buffers are known to be zero (#3194), so that a
 * muted source does not clear all of them on every tick: for each mix,
 * source->audio_output_zero_channels counts the channels at its end that
 * nothing wrote since they were cleared. 0, a new source's value, knows
 * nothing. Only the audio mix thread uses it.
 *
 * Whatever writes to audio_output_buf reports it here. Included by
 * obs-internal.h, after struct obs_source. */

#define OBS_SOURCE_AUDIO_CHANNEL_BYTES (AUDIO_OUTPUT_FRAMES * sizeof(float))

/* The first `channels` channels of the mix were written. */
static inline void obs_source_audio_zero_written(struct obs_source *source, size_t mix, size_t channels)
{
	const size_t left = channels < MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS - channels : 0;
	if (source->audio_output_zero_channels[mix] > left)
		source->audio_output_zero_channels[mix] = (uint8_t)left;
}

/* The first `bytes` bytes of the mix were cleared. */
static inline void obs_source_audio_zero_cleared(struct obs_source *source, size_t mix, size_t bytes)
{
	const size_t dirty = MAX_AUDIO_CHANNELS - source->audio_output_zero_channels[mix];
	if (bytes >= dirty * OBS_SOURCE_AUDIO_CHANNEL_BYTES)
		source->audio_output_zero_channels[mix] = MAX_AUDIO_CHANNELS;
}

/* The mix is multiplied by a volume: an infinite or NaN one makes NaN of a
 * zero. */
static inline void obs_source_audio_zero_multiplied(struct obs_source *source, size_t mix)
{
	source->audio_output_zero_channels[mix] = 0;
}

/* The source's own audio_render callback had every buffer. */
static inline void obs_source_audio_zero_forget(struct obs_source *source)
{
	memset(source->audio_output_zero_channels, 0, sizeof(source->audio_output_zero_channels));
}

/* Clears every mix and channel that is not known to be zero. */
static inline void obs_source_audio_zero_clear_all(struct obs_source *source)
{
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		const size_t dirty = MAX_AUDIO_CHANNELS - source->audio_output_zero_channels[mix];
		if (!dirty)
			continue;
		/* a mix's channels follow each other */
		memset(source->audio_output_buf[mix][0], 0, dirty * OBS_SOURCE_AUDIO_CHANNEL_BYTES);
		source->audio_output_zero_channels[mix] = MAX_AUDIO_CHANNELS;
	}
}
