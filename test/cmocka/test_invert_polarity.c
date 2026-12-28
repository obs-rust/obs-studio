/* SPDX-License-Identifier: GPL-2.0-or-later */
/* Characterization of the invert polarity filter's audio callback before its
 * Rust port (#7696): every sample changes its sign, and the loop stops at the
 * first plane that is not there. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <math.h>
#include <string.h>
#include <cmocka.h>

#include "../../plugins/obs-filters/invert-audio-polarity.c.h"

const char *obs_module_text(const char *text)
{
	return text;
}

#define FRAMES 5

static void assert_same_bits(const float *got, const float *want)
{
	assert_memory_equal(got, want, sizeof(float) * FRAMES);
}

static void every_sample_changes_its_sign(void **state)
{
	(void)state;
	float left[FRAMES] = {1.0f, -0.25f, 0.0f, -0.0f, INFINITY};
	float right[FRAMES] = {0.5f, 0.5f, 0.5f, 0.5f, 0.5f};
	const float left_want[FRAMES] = {-1.0f, 0.25f, -0.0f, 0.0f, -INFINITY};
	const float right_want[FRAMES] = {-0.5f, -0.5f, -0.5f, -0.5f, -0.5f};
	struct obs_audio_data audio = {.data = {(uint8_t *)left, (uint8_t *)right}, .frames = FRAMES};

	assert_ptr_equal(invert_polarity_filter.filter_audio(NULL, &audio), &audio);
	assert_same_bits(left, left_want);
	assert_same_bits(right, right_want);
}

static void a_missing_plane_ends_the_loop(void **state)
{
	(void)state;
	float first[FRAMES] = {1.0f, 1.0f, 1.0f, 1.0f, 1.0f};
	float third[FRAMES] = {1.0f, 1.0f, 1.0f, 1.0f, 1.0f};
	const float first_want[FRAMES] = {-1.0f, -1.0f, -1.0f, -1.0f, -1.0f};
	const float third_want[FRAMES] = {1.0f, 1.0f, 1.0f, 1.0f, 1.0f};
	struct obs_audio_data audio = {.data = {(uint8_t *)first, NULL, (uint8_t *)third}, .frames = FRAMES};

	invert_polarity_filter.filter_audio(NULL, &audio);
	assert_same_bits(first, first_want);
	assert_same_bits(third, third_want);
}

static void all_planes_and_no_frames(void **state)
{
	(void)state;
	float planes[MAX_AV_PLANES][FRAMES];
	struct obs_audio_data audio = {.frames = 0};
	for (size_t c = 0; c < MAX_AV_PLANES; c++) {
		for (size_t i = 0; i < FRAMES; i++)
			planes[c][i] = (float)(c + 1);
		audio.data[c] = (uint8_t *)planes[c];
	}

	invert_polarity_filter.filter_audio(NULL, &audio);
	assert_true(planes[0][0] > 0.0f);

	audio.frames = FRAMES;
	invert_polarity_filter.filter_audio(NULL, &audio);
	for (size_t c = 0; c < MAX_AV_PLANES; c++) {
		for (size_t i = 0; i < FRAMES; i++)
			assert_true(planes[c][i] == -(float)(c + 1));
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(every_sample_changes_its_sign),
		cmocka_unit_test(a_missing_plane_ends_the_loop),
		cmocka_unit_test(all_planes_and_no_frames),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
