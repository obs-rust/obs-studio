/* From plugins/obs-filters/gain-filter.c.h before the Phase 7 pilot
 * (#7368), braces added by this tree's clang-format: the filter state and its
 * audio callback. The wrapper supplies the libobs headers the build PCH would. */

struct gain_data {
	obs_source_t *context;
	size_t channels;
	float multiple;
};

static struct obs_audio_data *gain_filter_audio(void *data, struct obs_audio_data *audio)
{
	struct gain_data *gf = data;
	const float multiple = gf->multiple;
	if (multiple == 1.0f) {
		return audio;
	}

	const size_t channels = gf->channels;
	const uint32_t frames = audio->frames;

	for (size_t c = 0; c < channels; c++) {
		float *dst = (float *)audio->data[c];
		if (dst) {
			for (size_t i = 0; i < frames; i++) {
				dst[i] *= multiple;
			}
		}
	}

	return audio;
}
