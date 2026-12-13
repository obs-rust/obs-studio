#include "libobs/build/libobs.pch.h"

/* The raw-audio packet a raw output receives (#6729). Moved verbatim out
 * of obs-output.c.h. */

static bool prepare_audio(struct obs_output *output, const struct audio_data *old, struct audio_data *new)
{
	if (obs_output_raw_audio_passthrough(output->info.flags)) {
		*new = *old;
		return true;
	}

	if (obs_output_raw_audio_video_unset(output->video_start_ts)) {
		pthread_mutex_lock(&output->pause.mutex);
		output->video_start_ts = output->pause.last_video_ts;
		pthread_mutex_unlock(&output->pause.mutex);
	}

	if (obs_output_raw_audio_video_unset(output->video_start_ts))
		return false;

	/* ------------------ */

	*new = *old;

	if (obs_output_raw_audio_before_video(old->timestamp, output->video_start_ts)) {
		uint64_t duration = obs_output_raw_audio_trim_duration(old->frames, output->sample_rate);
		uint64_t cutoff;

		if (obs_output_raw_audio_ends_before(old->timestamp, duration, output->video_start_ts))
			return false;

		cutoff = obs_output_raw_audio_cut_ns(output->video_start_ts, old->timestamp);
		new->timestamp = obs_output_raw_audio_cut_ts(new->timestamp, cutoff);

		cutoff = obs_output_raw_audio_trim_frames(cutoff, output->sample_rate);

		for (size_t i = 0; i < output->planes; i++)
			new->data[i] += obs_output_raw_audio_cut_bytes(output->audio_size, cutoff);
		new->frames = obs_output_raw_audio_cut_frames(new->frames, cutoff);
	}

	return true;
}
