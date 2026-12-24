#include "libobs/build/libobs.pch.h"

/* apply_audio_volume() and apply_audio_actions(), with their helpers
 * multiply_output_audio(), multiply_vol_data() and apply_audio_action(), the
 * last step of a source's audio render on the audio mix thread, moved
 * verbatim out of obs-source.c.h (#5915). apply_audio_volume() is now
 * obs_source_apply_audio_volume(), no longer static: obs-internal.h declares
 * it (hidden, no EXPORT) for custom_audio_render() and
 * process_audio_source_tick(), because this file comes before obs-source.c.h
 * in the unity group. */

/* See obs-source-audio-known-zero.h. */
volatile bool obs_source_audio_shared[1 << OBS_SOURCE_AUDIO_SHARED_BITS];

/* The multiplies go through obs-source-volume-mul.c, on plain pointers and
 * counts. A mix's channel buffers are consecutive (allocate_audio_output_buffer()),
 * so multiply_output_audio() multiplies them as one block from channel 0. */
static inline void multiply_output_audio(obs_source_t *source, size_t mix, size_t channels, float vol)
{
	obs_source_audio_zero_multiplied(source, mix);
	obs_source_volume_mul_block(source->audio_output_buf[mix][0], AUDIO_OUTPUT_FRAMES * channels, vol);
}

static inline void multiply_vol_data(obs_source_t *source, size_t mix, size_t channels, float *vol_data)
{
	obs_source_audio_zero_multiplied(source, mix);
	for (size_t ch = 0; ch < channels; ch++)
		obs_source_volume_mul_data(source->audio_output_buf[mix][ch], vol_data, AUDIO_OUTPUT_FRAMES);
}

static inline void apply_audio_action(obs_source_t *source, const struct audio_action *action)
{
	switch (action->type) {
	case AUDIO_ACTION_VOL:
		source->volume = action->vol;
		break;
	case AUDIO_ACTION_MUTE:
		source->muted = action->set;
		break;
	case AUDIO_ACTION_PTT:
		source->push_to_talk_pressed = action->set;
		break;
	case AUDIO_ACTION_PTM:
		source->push_to_mute_pressed = action->set;
		break;
	}
}

/* Each action's clamp, frame and stop, how far the previous volume fills and
 * the mixes multiplied go through obs-source-audio-place.c, on values. The
 * queue and its mutex, apply_audio_action(), the get_source_volume() calls
 * (before the loop and after each applied action, so the push-to-talk and
 * push-to-mute state of each action is seen), the volume array and
 * multiply_vol_data() stay here. source->audio_ts is read where it was:
 * once for the clamp, again when the clamp applies, and again for the
 * frame. */
static void apply_audio_actions(obs_source_t *source, size_t channels, size_t sample_rate)
{
	float vol_data[AUDIO_OUTPUT_FRAMES];
	float cur_vol = get_source_volume(source, source->audio_ts);
	size_t frame_num = 0;

	pthread_mutex_lock(&source->audio_actions_mutex);

	for (size_t i = 0; i < source->audio_actions.num; i++) {
		struct audio_action action = source->audio_actions.array[i];
		uint64_t timestamp = action.timestamp;
		size_t new_frame_num;

		if (obs_source_audio_place_older(timestamp, source->audio_ts))
			timestamp = source->audio_ts;

		new_frame_num = obs_source_audio_place_action_frame(timestamp, source->audio_ts, sample_rate);

		if (obs_source_audio_place_action_stops(new_frame_num))
			break;

		da_erase(source->audio_actions, i--);

		apply_audio_action(source, &action);

		size_t fill_end = obs_source_audio_place_fill_end(frame_num, new_frame_num);
		for (; frame_num < fill_end; frame_num++)
			vol_data[frame_num] = cur_vol;

		cur_vol = get_source_volume(source, timestamp);
	}

	for (; frame_num < AUDIO_OUTPUT_FRAMES; frame_num++)
		vol_data[frame_num] = cur_vol;

	pthread_mutex_unlock(&source->audio_actions_mutex);

	/* source->audio_mixers is read once per mix, as before. */
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		if (obs_source_audio_place_mix_on(source->audio_mixers, mix))
			multiply_vol_data(source, mix, channels, vol_data);
	}
}

/* Whether the first queued action is due, and skip, clear or multiply, go
 * through obs-source-volume.c, on values. The queue and its mutex,
 * apply_audio_actions(), conv_frames_to_time(), the memset and the multiply
 * stay here. */
void obs_source_apply_audio_volume(obs_source_t *source, uint32_t mixers, size_t channels, size_t sample_rate)
{
	/* Set only when an action is pending, and read under the same guard;
	 * MSVC's flow analysis cannot carry that across the branch: C4701 at
	 * /W4. Zero-initializing cannot be observed, the read is guarded. */
	struct audio_action action = {0};
	bool actions_pending;
	float vol;

	pthread_mutex_lock(&source->audio_actions_mutex);

	actions_pending = source->audio_actions.num > 0;
	if (actions_pending)
		action = source->audio_actions.array[0];

	pthread_mutex_unlock(&source->audio_actions_mutex);

	if (actions_pending) {
		uint64_t duration = conv_frames_to_time(sample_rate, AUDIO_OUTPUT_FRAMES);

		if (obs_source_volume_action_due(action.timestamp, source->audio_ts, duration)) {
			apply_audio_actions(source, channels, sample_rate);
			return;
		}
	}

	vol = get_source_volume(source, source->audio_ts);

	switch (obs_source_volume_step(vol, mixers)) {
	case OBS_SOURCE_VOLUME_SKIP:
		return;
	case OBS_SOURCE_VOLUME_CLEAR:
		obs_source_audio_zero_clear_all(source);
		return;
	case OBS_SOURCE_VOLUME_MULTIPLY:
	default:
		break;
	}

	/* source->audio_mixers is read once per mix, as before. */
	for (size_t mix = 0; mix < MAX_AUDIO_MIXES; mix++) {
		if (obs_source_volume_mixes(source->audio_mixers, mixers, mix))
			multiply_output_audio(source, mix, channels, vol);
	}
}
