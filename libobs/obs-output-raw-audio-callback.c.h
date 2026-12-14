#include "libobs/build/libobs.pch.h"

/* The audio a raw output receives from each mix it is connected to
 * (#6757). Moved verbatim out of obs-output.c.h. */

static inline bool data_active(struct obs_output *output);

static void default_raw_audio_callback(void *param, size_t mix_idx, struct audio_data *in)
{
	struct obs_output *output = param;
	struct audio_data out;
	size_t frame_size_bytes;

	if (!data_active(output))
		return;

	/* -------------- */

	if (!prepare_audio(output, in, &out))
		return;
	/* the audio is already in the output's format: step by its bytes per
	 * sample per plane, not by a float (#6502) */
	if (audio_pause_check(&output->pause, &out, output->sample_rate, output->audio_size))
		return;
	if (obs_output_raw_audio_start_unset(output->audio_start_ts)) {
		output->audio_start_ts = out.timestamp;
	}

	frame_size_bytes = obs_output_raw_audio_block_bytes(output->audio_size);

	for (size_t i = 0; i < output->planes; i++)
		deque_push_back(&output->audio_buffer[mix_idx][i], out.data[i],
				obs_output_raw_audio_push_bytes(out.frames, output->audio_size));

	/* -------------- */

	while (obs_output_raw_audio_can_pop(output->audio_buffer[mix_idx][0].size, frame_size_bytes)) {
		for (size_t i = 0; i < output->planes; i++) {
			deque_pop_front(&output->audio_buffer[mix_idx][i], output->audio_data[i], frame_size_bytes);
			out.data[i] = (uint8_t *)output->audio_data[i];
		}

		out.frames = AUDIO_OUTPUT_FRAMES;
		out.timestamp = obs_output_raw_audio_block_ts(
			output->audio_start_ts, audio_frames_to_ns(output->sample_rate, output->total_audio_frames));

		pthread_mutex_lock(&output->pause.mutex);
		out.timestamp = obs_output_raw_audio_paused_ts(out.timestamp, output->pause.ts_offset);
		pthread_mutex_unlock(&output->pause.mutex);

		output->total_audio_frames = obs_output_raw_audio_next_frames(output->total_audio_frames);

		const uint64_t profiler_start = obs_output_profiler_begin();
		if (output->info.raw_audio2)
			output->info.raw_audio2(output->context.data, mix_idx, &out);
		else
			output->info.raw_audio(output->context.data, &out);
		obs_output_profiler_end(&output->profiler, profiler_start);
	}
}
