#include "libobs/build/libobs.pch.h"

/* The two helpers obs_output_begin_data_capture() runs before it hooks the
 * encoders (#6713): pair_encoders() pairs the first video encoder with each
 * unpaired audio encoder, calculate_batch_size() sizes the interleaver's
 * batch from every encoder's packet interval. Moved verbatim out of
 * obs-output.c.h. */

/* Defined by obs-output.c.h in the same core-output unity group. */
static bool get_first_video_encoder_index(const struct obs_output *output, size_t *index);

static inline void pair_encoders(obs_output_t *output)
{
	size_t first_venc_idx;
	if (!get_first_video_encoder_index(output, &first_venc_idx))
		return;
	struct obs_encoder *video = output->video_encoders[first_venc_idx];

	pthread_mutex_lock(&video->init_mutex);
	if (!obs_output_begin_pair_video(video->active)) {
		pthread_mutex_unlock(&video->init_mutex);
		return;
	}

	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		struct obs_encoder *audio = output->audio_encoders[i];
		if (!audio)
			continue;

		pthread_mutex_lock(&audio->init_mutex);
		if (obs_output_begin_pair_audio(audio->active, audio->paired_encoders.num)) {
			obs_weak_encoder_t *weak_audio = obs_encoder_get_weak_encoder(audio);
			obs_weak_encoder_t *weak_video = obs_encoder_get_weak_encoder(video);
			da_push_back(video->paired_encoders, &weak_audio);
			da_push_back(audio->paired_encoders, &weak_video);
		}
		pthread_mutex_unlock(&audio->init_mutex);
	}
	pthread_mutex_unlock(&video->init_mutex);
}

static void calculate_batch_size(struct obs_output *output)
{
	output->interleaver_max_batch_size = 0;

	/* With no video, obs_get_video_info() leaves ovi unwritten: add no video
	 * interval rather than divide by an uninitialized fps_num (#6950). */
	struct obs_video_info ovi;
	bool have_video = obs_get_video_info(&ovi);
	DARRAY(uint64_t) intervals;
	da_init(intervals);

	/* Step 1: Calculate the interval between packets of each encoder. */
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (!have_video || !output->video_encoders[i])
			continue;

		uint64_t encoder_interval = obs_output_begin_video_interval(
			ovi.fps_num, ovi.fps_den, obs_encoder_get_frame_rate_divisor(output->video_encoders[i]));
		da_push_back(intervals, &encoder_interval);
	}

	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (!output->audio_encoders[i])
			continue;

		uint32_t sample_rate = obs_encoder_get_sample_rate(output->audio_encoders[i]);
		size_t frame_size = obs_encoder_get_frame_size(output->audio_encoders[i]);
		uint64_t encoder_interval = obs_output_begin_audio_interval(sample_rate, frame_size);
		da_push_back(intervals, &encoder_interval);
	}

	/* Step 2: how many packets of each encoder fit into twice the largest interval. */
	output->interleaver_max_batch_size = obs_output_begin_batch_size(intervals.array, intervals.num);

	blog(LOG_DEBUG, "Maximum interleaver batch size for '%s' calculated to be %zu packets",
	     obs_output_get_name(output), output->interleaver_max_batch_size);

	da_free(intervals);
}
