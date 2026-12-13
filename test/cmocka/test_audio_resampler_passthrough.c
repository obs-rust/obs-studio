#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <setjmp.h>
#include <cmocka.h>

#include "media-io/audio-resampler.h"

/* A resampler whose input and output share rate, format and layout, with real
 * FFmpeg (#6571). FFmpeg only copies there: every packet comes back bit for
 * bit, with as many frames and a 0 timestamp offset, before compensation
 * engages. Once it engages the packets are resampled and keep coming. The
 * C reference converts through FFmpeg and the Rust core copies without it;
 * both must give these results. */

#define FRAMES 1024
#define CHANNELS 2

static uint8_t input_data[MAX_AV_PLANES][FRAMES * CHANNELS * 4];

static size_t sample_size(enum audio_format format)
{
	return get_audio_bytes_per_channel(format);
}

/* Distinct finite samples: floats within [-1, 1], integers over their range. */
static void fill_input(enum audio_format format, uint32_t seed)
{
	const size_t planes = get_audio_planes(format, SPEAKERS_STEREO);
	const size_t per_plane = (is_audio_planar(format) ? 1 : CHANNELS) * FRAMES;
	uint32_t state = seed * 2654435761u + 1;
	for (size_t p = 0; p < planes; p++) {
		for (size_t i = 0; i < per_plane; i++) {
			state = state * 1664525u + 1013904223u;
			if (format == AUDIO_FORMAT_FLOAT || format == AUDIO_FORMAT_FLOAT_PLANAR) {
				float v = (float)(int32_t)(state >> 8) / (float)(1 << 23) - 1.0f;
				memcpy(&input_data[p][i * 4], &v, 4);
			} else {
				memcpy(&input_data[p][i * sample_size(format)], &state, sample_size(format));
			}
		}
	}
}

static bool resample(audio_resampler_t *rs, uint32_t in_frames, uint8_t *output[MAX_AV_PLANES], uint32_t *frames,
		     uint64_t *offset)
{
	const uint8_t *input[MAX_AV_PLANES] = {0};
	for (size_t p = 0; p < MAX_AV_PLANES; p++)
		input[p] = input_data[p];
	memset(output, 0, sizeof(uint8_t *) * MAX_AV_PLANES);
	*frames = 0;
	*offset = UINT64_MAX;
	return audio_resampler_resample(rs, output, frames, offset, input, in_frames);
}

static void same_format_copies_exactly(void **state)
{
	(void)state;
	const enum audio_format formats[] = {
		AUDIO_FORMAT_U8BIT,        AUDIO_FORMAT_16BIT,        AUDIO_FORMAT_32BIT,
		AUDIO_FORMAT_FLOAT,        AUDIO_FORMAT_U8BIT_PLANAR, AUDIO_FORMAT_16BIT_PLANAR,
		AUDIO_FORMAT_32BIT_PLANAR, AUDIO_FORMAT_FLOAT_PLANAR,
	};
	const uint32_t packets[] = {16, FRAMES, 32, FRAMES, 480};

	for (size_t f = 0; f < sizeof(formats) / sizeof(formats[0]); f++) {
		const struct resample_info info = {48000, formats[f], SPEAKERS_STEREO};
		audio_resampler_t *rs = audio_resampler_create(&info, &info);
		assert_non_null(rs);
		const size_t planes = get_audio_planes(formats[f], SPEAKERS_STEREO);

		for (size_t k = 0; k < sizeof(packets) / sizeof(packets[0]); k++) {
			fill_input(formats[f], (uint32_t)(f * 16 + k));
			/* Compensation on, inside its dead band: it never engages. */
			audio_resampler_set_compensation_error(rs, 0);
			uint8_t *output[MAX_AV_PLANES];
			uint32_t frames;
			uint64_t offset;
			assert_true(resample(rs, packets[k], output, &frames, &offset));
			assert_int_equal(frames, packets[k]);
			assert_int_equal(offset, 0);
			const size_t bytes = get_audio_size(formats[f], SPEAKERS_STEREO, frames);
			for (size_t p = 0; p < planes; p++) {
				assert_non_null(output[p]);
				assert_memory_equal(output[p], input_data[p], bytes);
			}
		}
		audio_resampler_destroy(rs);
	}
}

static void resamples_once_compensation_engages(void **state)
{
	(void)state;
	const struct resample_info info = {48000, AUDIO_FORMAT_FLOAT_PLANAR, SPEAKERS_STEREO};
	audio_resampler_t *rs = audio_resampler_create(&info, &info);
	assert_non_null(rs);
	fill_input(AUDIO_FORMAT_FLOAT_PLANAR, 7);

	uint8_t *output[MAX_AV_PLANES];
	uint32_t frames;
	uint64_t offset;
	audio_resampler_set_compensation_error(rs, 0);
	assert_true(resample(rs, 480, output, &frames, &offset));
	assert_int_equal(frames, 480);
	assert_int_equal(offset, 0);

	/* 20 ms behind: compensation engages and stays engaged, also once the
	 * error is back to 0. Every packet still converts, within the 1/512
	 * plus 2 frames the resampler leaves room for. */
	uint64_t total = 0;
	for (int k = 0; k < 200; k++) {
		audio_resampler_set_compensation_error(rs, k < 100 ? 20000000 : 0);
		assert_true(resample(rs, 480, output, &frames, &offset));
		/* FFmpeg also hands back what its filter delayed (under 64 frames). */
		assert_true(frames <= 480 + 480 / 512 + 2 + 64);
		assert_true(offset < 1000000000ull);
		if (frames) {
			assert_non_null(output[0]);
			assert_non_null(output[1]);
		}
		total += frames;
	}
	assert_true(total > 200 * 480 - 2048);
	assert_true(total < 200 * 480 + 2048);
	audio_resampler_destroy(rs);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(same_format_copies_exactly),
		cmocka_unit_test(resamples_once_compensation_engages),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
