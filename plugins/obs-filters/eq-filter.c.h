#include "plugins/obs-filters/build/obs-filters.pch.h"

#define LOW_FREQ 800.0f
#define HIGH_FREQ 5000.0f

struct eq_channel_state {
	float lf_delay0;
	float lf_delay1;
	float lf_delay2;
	float lf_delay3;

	float hf_delay0;
	float hf_delay1;
	float hf_delay2;
	float hf_delay3;

	float sample_delay1;
	float sample_delay2;
	float sample_delay3;
};

struct eq_data {
	obs_source_t *context;
	size_t channels;
	struct eq_channel_state eqs[MAX_AUDIO_CHANNELS];
	float lf;
	float hf;
	float low_gain;
	float mid_gain;
	float high_gain;
};

static const char *eq_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return obs_module_text("3BandEq");
}

static void eq_update(void *data, obs_data_t *settings)
{
	struct eq_data *eq = data;
	eq->low_gain = db_to_mul((float)obs_data_get_double(settings, "low"));
	eq->mid_gain = db_to_mul((float)obs_data_get_double(settings, "mid"));
	eq->high_gain = db_to_mul((float)obs_data_get_double(settings, "high"));
}

static void eq_defaults(obs_data_t *defaults)
{
	obs_data_set_default_double(defaults, "low", 0.0);
	obs_data_set_default_double(defaults, "mid", 0.0);
	obs_data_set_default_double(defaults, "high", 0.0);
}

static obs_properties_t *eq_properties(void *unused)
{
	obs_properties_t *props = obs_properties_create();
	obs_property_t *p;

#define make_db_slider(name)                                                                                   \
	p = obs_properties_add_float_slider(props, name, obs_module_text("3BandEq." name), -20.0, 20.0, 0.1); \
	obs_property_float_set_suffix(p, " dB");

	make_db_slider("high");
	make_db_slider("mid");
	make_db_slider("low");
#undef make_db_slider

	UNUSED_PARAMETER(unused);
	return props;
}

static void *eq_create(obs_data_t *settings, obs_source_t *filter)
{
	struct eq_data *eq = bzalloc(sizeof(*eq));
	eq->channels = audio_output_get_channels(obs_get_audio());
	eq->context = filter;

	float freq = (float)audio_output_get_sample_rate(obs_get_audio());
	eq->lf = 2.0f * sinf((float)((double)M_PI * (double)LOW_FREQ / (double)freq));
	eq->hf = 2.0f * sinf((float)((double)M_PI * (double)HIGH_FREQ / (double)freq));

	eq_update(eq, settings);
	return eq;
}

static void eq_destroy(void *data)
{
	struct eq_data *eq = data;
	bfree(eq);
}

#define EQ_EPSILON (1.0f / 4294967295.0f)

static struct obs_audio_data *eq_filter_audio(void *data, struct obs_audio_data *audio)
{
	struct eq_data *eq = data;
	const uint32_t frames = audio->frames;
	const float lf = eq->lf;
	const float hf = eq->hf;
	const float low_gain = eq->low_gain;
	const float mid_gain = eq->mid_gain;
	const float high_gain = eq->high_gain;

	for (size_t c = 0; c < eq->channels; c++) {
		float *adata = (float *)audio->data[c];
		struct eq_channel_state *channel = &eq->eqs[c];

		float lf_delay0 = channel->lf_delay0;
		float lf_delay1 = channel->lf_delay1;
		float lf_delay2 = channel->lf_delay2;
		float lf_delay3 = channel->lf_delay3;

		float hf_delay0 = channel->hf_delay0;
		float hf_delay1 = channel->hf_delay1;
		float hf_delay2 = channel->hf_delay2;
		float hf_delay3 = channel->hf_delay3;

		float sample_delay1 = channel->sample_delay1;
		float sample_delay2 = channel->sample_delay2;
		float sample_delay3 = channel->sample_delay3;

		for (size_t i = 0; i < frames; i++) {
			/* Keep non-finite input out of the feedback and delay state. */
			const float sample = isfinite(adata[i]) ? adata[i] : 0.0f;

			lf_delay0 += lf * (sample - lf_delay0) + EQ_EPSILON;
			lf_delay1 += lf * (lf_delay0 - lf_delay1);
			lf_delay2 += lf * (lf_delay1 - lf_delay2);
			lf_delay3 += lf * (lf_delay2 - lf_delay3);

			const float l = lf_delay3;

			hf_delay0 += hf * (sample - hf_delay0) + EQ_EPSILON;
			hf_delay1 += hf * (hf_delay0 - hf_delay1);
			hf_delay2 += hf * (hf_delay1 - hf_delay2);
			hf_delay3 += hf * (hf_delay2 - hf_delay3);

			const float h = sample_delay3 - hf_delay3;
			const float m = sample_delay3 - (h + l);

			sample_delay3 = sample_delay2;
			sample_delay2 = sample_delay1;
			sample_delay1 = sample;

			adata[i] = l * low_gain + m * mid_gain + h * high_gain;
		}

		channel->lf_delay0 = lf_delay0;
		channel->lf_delay1 = lf_delay1;
		channel->lf_delay2 = lf_delay2;
		channel->lf_delay3 = lf_delay3;

		channel->hf_delay0 = hf_delay0;
		channel->hf_delay1 = hf_delay1;
		channel->hf_delay2 = hf_delay2;
		channel->hf_delay3 = hf_delay3;

		channel->sample_delay1 = sample_delay1;
		channel->sample_delay2 = sample_delay2;
		channel->sample_delay3 = sample_delay3;
	}

	return audio;
}

struct obs_source_info eq_filter = {
	.id = "basic_eq_filter",
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = eq_name,
	.create = eq_create,
	.destroy = eq_destroy,
	.update = eq_update,
	.filter_audio = eq_filter_audio,
	.get_defaults = eq_defaults,
	.get_properties = eq_properties,
};

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef LOW_FREQ
#undef HIGH_FREQ
#undef EQ_EPSILON
