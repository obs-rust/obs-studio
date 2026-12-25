/* From plugins/obs-filters/invert-audio-polarity.c.h before its port (#7696),
 * braces added by this tree's clang-format:
 * the audio callback. The wrapper supplies the libobs headers the build PCH
 * would. */

static struct obs_audio_data *invert_polarity_filter_audio(void *unused, struct obs_audio_data *audio)
{
	float **adata = (float **)audio->data;

	for (size_t c = 0; c < MAX_AV_PLANES; c++) {
		register float *channel_data = adata[c];
		register float *channel_end = channel_data + audio->frames;

		if (!channel_data) {
			break;
		}

		while (channel_data < channel_end) {
			*(channel_data++) *= -1.0f;
		}
	}

	UNUSED_PARAMETER(unused);
	return audio;
}
