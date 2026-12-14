#include "libobs/build/libobs.pch.h"

/* A raw output's audio format, start timestamps and pause state, reset
 * on its first start (#6774). Moved verbatim out of obs-output.c.h. */

static inline void clear_raw_audio_buffers(obs_output_t *output);

static void reset_raw_output(obs_output_t *output)
{
	clear_raw_audio_buffers(output);

	if (output->audio) {
		const struct audio_output_info *aoi = audio_output_get_info(output->audio);
		struct audio_convert_info conv = output->audio_conversion;
		struct audio_convert_info info = {
			aoi->samples_per_sec,
			aoi->format,
			aoi->speakers,
		};

		/* Each conversion field that is set (a rate that is not 0, a format
		 * and speakers that are not unknown) replaces the mix's: the rule
		 * get_audio_info() fills an encoder's audio with. */
		if (output->audio_conversion_set) {
			const struct obs_encoder_audio_fill set = {
				.format = (int)conv.format,
				.samples_per_sec = conv.samples_per_sec,
				.speakers = (int)conv.speakers,
			};
			const struct obs_encoder_audio_fill mix = {
				.format = (int)info.format,
				.samples_per_sec = info.samples_per_sec,
				.speakers = (int)info.speakers,
			};
			const struct obs_encoder_audio_fill out = obs_encoder_size_audio_defaults(&set, &mix);
			info.samples_per_sec = out.samples_per_sec;
			info.format = (enum audio_format)out.format;
			info.speakers = (enum speaker_layout)out.speakers;
		}

		output->sample_rate = info.samples_per_sec;
		output->planes = get_audio_planes(info.format, info.speakers);
		output->total_audio_frames = 0;
		output->audio_size = get_audio_size(info.format, info.speakers, 1);
	}

	output->audio_start_ts = 0;
	output->video_start_ts = 0;

	pause_reset(&output->pause);
}
