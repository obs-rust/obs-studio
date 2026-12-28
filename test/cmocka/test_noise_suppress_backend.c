/* SPDX-License-Identifier: GPL-2.0-or-later */
/* #6571: the noise suppression filter creates only the backend its method
 * uses, RNNoise or Speex, and the other one when the method changes to it.
 * The settings can change on the UI thread while the audio thread filters, so
 * a backend must be complete before the audio thread can see the change.
 *
 * The filter is built here with stand-ins for both libraries that count their
 * states. Each state adds to its output how many frames it has filtered, so a
 * state that was lost, shared or created again changes the output. */
#define LIBRNNOISE_ENABLED
#define LIBSPEEXDSP_ENABLED
#include "plugins/obs-filters/build/obs-filters-noise-suppress.pch.h"

#define FRAMES 480 /* 10 ms at 48 kHz: no resampler for RNNoise */
#define CHANNELS 2

static audio_t *test_audio(void)
{
	return NULL;
}

static uint32_t test_sample_rate(const audio_t *audio)
{
	UNUSED_PARAMETER(audio);
	return 48000;
}

static size_t test_channels(const audio_t *audio)
{
	UNUSED_PARAMETER(audio);
	return CHANNELS;
}

#define obs_get_audio test_audio
#define audio_output_get_sample_rate test_sample_rate
#define audio_output_get_channels test_channels
#include "plugins/obs-filters/noise-suppress-filter.c.h"
#undef obs_get_audio
#undef audio_output_get_sample_rate
#undef audio_output_get_channels

const char *obs_module_text(const char *text)
{
	return text;
}

struct counts {
	int created;
	int destroyed;
};

static struct counts rnn, spx;
static int failures;

/* The filter under test, once it exists, and whether the audio thread could
 * see a method whose states were still being created. */
static struct noise_suppress_data *filter;
static bool seen_too_early;

static void check(bool passed, const char *what)
{
	if (!passed) {
		fprintf(stderr, "FAIL: %s (RNNoise %d created, %d destroyed; Speex %d created, %d destroyed)\n", what,
			rnn.created, rnn.destroyed, spx.created, spx.destroyed);
		failures++;
	}
}

struct DenoiseState {
	int frames;
};

DenoiseState *rnnoise_create(RNNModel *model)
{
	UNUSED_PARAMETER(model);
	rnn.created++;
	if (filter && filter->use_rnnoise)
		seen_too_early = true;
	return bzalloc(sizeof(DenoiseState));
}

void rnnoise_destroy(DenoiseState *state)
{
	/* like the library, this does not accept NULL */
	state->frames = 0;
	rnn.destroyed++;
	bfree(state);
}

float rnnoise_process_frame(DenoiseState *state, float *out, const float *in)
{
	state->frames++;
	for (size_t i = 0; i < FRAMES; i++)
		out[i] = in[i] + (float)state->frames * 1024.0f;
	return 0.0f;
}

struct SpeexPreprocessState_ {
	int frames;
};

SpeexPreprocessState *speex_preprocess_state_init(int frame_size, int sampling_rate)
{
	UNUSED_PARAMETER(frame_size);
	UNUSED_PARAMETER(sampling_rate);
	spx.created++;
	if (filter && !filter->use_rnnoise)
		seen_too_early = true;
	return bzalloc(sizeof(SpeexPreprocessState));
}

void speex_preprocess_state_destroy(SpeexPreprocessState *state)
{
	/* like the library, this does not accept NULL */
	state->frames = 0;
	spx.destroyed++;
	bfree(state);
}

int speex_preprocess_ctl(SpeexPreprocessState *state, int request, void *value)
{
	UNUSED_PARAMETER(state);
	UNUSED_PARAMETER(request);
	UNUSED_PARAMETER(value);
	return 0;
}

int speex_preprocess_run(SpeexPreprocessState *state, spx_int16_t *samples)
{
	state->frames++;
	for (size_t i = 0; i < FRAMES; i++)
		samples[i] = (spx_int16_t)(samples[i] + state->frames * 2048);
	return 1;
}

static struct noise_suppress_data *create(const char *method)
{
	rnn = spx = (struct counts){0};
	seen_too_early = false;
	filter = NULL;

	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "method", method);
	filter = noise_suppress_create(settings, NULL);
	obs_data_release(settings);
	return filter;
}

static void set_method(struct noise_suppress_data *ng, const char *method)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "method", method);
	noise_suppress_update(ng, settings);
	obs_data_release(settings);
}

static void destroy(struct noise_suppress_data *ng)
{
	noise_suppress_destroy(ng);
	filter = NULL;
	check(rnn.created == rnn.destroyed && spx.created == spx.destroyed, "a state was not destroyed exactly once");
}

/* Filters 10 ms of silence. True if every sample of both channels is what a
 * state gives that has now filtered this many frames. */
static bool filters(struct noise_suppress_data *ng, bool rnnoise, int frames)
{
	static float silence[FRAMES];
	static uint64_t timestamp = 1000000000;
	struct obs_audio_data in = {.frames = FRAMES, .timestamp = timestamp};
	for (size_t c = 0; c < CHANNELS; c++)
		in.data[c] = (uint8_t *)silence;
	timestamp += 10000000;

	struct obs_audio_data *out = noise_suppress_filter_audio(ng, &in);
	if (!out || out == &in || out->frames != FRAMES)
		return false;

	const float expected = rnnoise ? (float)frames * 1024.0f / 32768.0f : (float)(frames * 2048) / 32768.0f;
	for (size_t c = 0; c < CHANNELS; c++) {
		const float *samples = (const float *)out->data[c];
		for (size_t i = 0; i < FRAMES; i++)
			if (samples[i] != expected)
				return false;
	}
	return true;
}

static void only_the_selected_backend(void)
{
	struct noise_suppress_data *ng = create("rnnoise");
	check(rnn.created == CHANNELS && spx.created == 0, "an RNNoise filter must create only RNNoise states");
	check(filters(ng, true, 1) && filters(ng, true, 2), "RNNoise output");
	set_method(ng, "rnnoise");
	check(rnn.created == CHANNELS && spx.created == 0, "an update without a method change must create nothing");
	check(filters(ng, true, 3), "RNNoise output after an update");
	destroy(ng);

	ng = create("speex");
	check(spx.created == CHANNELS && rnn.created == 0, "a Speex filter must create only Speex states");
	check(filters(ng, false, 1) && filters(ng, false, 2), "Speex output");
	destroy(ng);
}

static void method_changes(void)
{
	struct noise_suppress_data *ng = create("rnnoise");
	check(filters(ng, true, 1), "RNNoise output before the change");

	set_method(ng, "speex");
	check(rnn.created == CHANNELS && spx.created == CHANNELS, "the change must create the Speex states once");
	check(!seen_too_early, "the audio thread could use Speex before its states were complete");
	check(filters(ng, false, 1), "Speex output after the change");

	/* back again: the first backend goes on with its history */
	set_method(ng, "rnnoise");
	check(rnn.created == CHANNELS && spx.created == CHANNELS, "a change back must create nothing");
	check(filters(ng, true, 2), "RNNoise must go on where it stopped");
	set_method(ng, "speex");
	check(filters(ng, false, 2), "Speex must go on where it stopped");
	destroy(ng);

	ng = create("speex");
	set_method(ng, "rnnoise");
	check(rnn.created == CHANNELS && spx.created == CHANNELS, "the change must create the RNNoise states once");
	check(!seen_too_early, "the audio thread could use RNNoise before its states were complete");
	check(filters(ng, true, 1), "RNNoise output after the change");
	destroy(ng);
}

/* A packet of any length comes out with every channel at a 16-byte boundary.
 * The volume meter does not measure a channel at another address: it shows
 * 0 dB (#7663). The two channels must not overlap either. */
static void channels_stay_aligned(void)
{
	static const uint32_t lengths[] = {1, 2, 3, 4, 5, 441, 480, 1022, 1023, 1024, 1025};
	static float left[1025], right[1025];
	for (size_t i = 0; i < OBS_COUNTOF(left); i++) {
		left[i] = 0.25f;
		right[i] = -0.25f;
	}

	for (size_t n = 0; n < OBS_COUNTOF(lengths); n++) {
		const uint32_t frames = lengths[n];
		struct noise_suppress_data *ng = create("rnnoise");
		struct obs_audio_data in = {.data = {(uint8_t *)left, (uint8_t *)right}, .frames = frames};
		int packets = 0;

		/* enough packets for 10 ms, and some more */
		for (uint32_t fed = 0; fed < 4 * FRAMES || packets < 3; fed += frames) {
			in.timestamp = 1000000000 + (uint64_t)fed * 1000000000 / 48000;
			struct obs_audio_data *out = noise_suppress_filter_audio(ng, &in);
			if (!out)
				continue;
			packets++;
			bool aligned = true, separate = out->frames == frames;
			for (size_t c = 0; c < CHANNELS; c++)
				aligned = aligned && ((uintptr_t)out->data[c] & 0xf) == 0;
			for (uint32_t i = 0; separate && i < frames; i++)
				separate = ((float *)out->data[0])[i] - ((float *)out->data[1])[i] == 0.5f;
			if (!aligned || !separate) {
				fprintf(stderr, "packets of %u frames: ", frames);
				check(aligned, "a channel is not at a 16-byte boundary");
				check(separate, "the channels are mixed up");
				break;
			}
		}
		destroy(ng);
	}
}

int main(void)
{
	only_the_selected_backend();
	method_changes();
	channels_stay_aligned();
	check(bnum_allocs() == 0, "memory leak");
	printf("noise suppression backend: %d failures\n", failures);
	return failures ? 1 : 0;
}
