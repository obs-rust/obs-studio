#pragma once

/* Which of a source's output buffers are known to be zero (#3194), so that a
 * muted source does not clear all of them on every tick: for each mix,
 * source->audio_output_zero_channels counts the channels at its end that
 * nothing wrote since they were cleared. 0, a new source's value, knows
 * nothing. Only the audio mix thread uses it.
 *
 * Whatever in libobs writes to audio_output_buf reports it here. A plugin can
 * write too, at any time, once obs_source_get_audio_mix() gave it the
 * buffers: from then on the source takes the full clear. libobs itself reads
 * them with obs_source_read_audio_mix(). Included by obs-internal.h, after
 * struct obs_source. */

#define OBS_SOURCE_AUDIO_CHANNEL_BYTES (AUDIO_OUTPUT_FRAMES * sizeof(float))

/* The sources whose buffers a plugin has. The getter must not change the
 * source (test_source_audio_buffer_getters), so this is a table by the hash
 * of its address. Two sources with one entry, or a new source at an old
 * address, only cost the full clear; entries are never removed. Defined next
 * to the clear, in obs-source-audio-volume-apply.c.h and its -fields.c.h: a
 * build has one of them. */
#define OBS_SOURCE_AUDIO_SHARED_BITS 10
extern volatile bool obs_source_audio_shared[1 << OBS_SOURCE_AUDIO_SHARED_BITS];

static inline volatile bool *obs_source_audio_shared_entry(const struct obs_source *source)
{
	const uint32_t hash = (uint32_t)((uintptr_t)source >> 4) * 2654435761u;
	return &obs_source_audio_shared[hash >> (32 - OBS_SOURCE_AUDIO_SHARED_BITS)];
}

/* A plugin gets the source's buffers. */
static inline void obs_source_audio_share(const struct obs_source *source)
{
	volatile bool *entry = obs_source_audio_shared_entry(source);
	if (!os_atomic_load_bool(entry))
		os_atomic_set_bool(entry, true);
}

/* obs_source_get_audio_mix() of a live source for libobs, which only reads
 * the buffers. */
static inline void obs_source_read_audio_mix(const struct obs_source *source, struct obs_source_audio_mix *audio)
{
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		for (size_t ch = 0; ch < MAX_AUDIO_CHANNELS; ch++)
			audio->output[mix].data[ch] = source->audio_output_buf[mix][ch];
	}
}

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
	if (os_atomic_load_bool(obs_source_audio_shared_entry(source)))
		obs_source_audio_zero_forget(source);

	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		const size_t dirty = MAX_AUDIO_CHANNELS - source->audio_output_zero_channels[mix];
		if (!dirty)
			continue;
		/* a mix's channels follow each other */
		memset(source->audio_output_buf[mix][0], 0, dirty * OBS_SOURCE_AUDIO_CHANNEL_BYTES);
		source->audio_output_zero_channels[mix] = MAX_AUDIO_CHANNELS;
	}
}
