#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdbool.h>
#include <cmocka.h>

#include "dshow-audio-rate.h"

/* OBS must request its own audio rate from a DirectShow device instead of
 * leaving AudioConfig::sampleRate at 0 (the device default). These assertions
 * pin the seam extracted for that fix: both common OBS rates reach the config
 * unchanged, so a 44.1 kHz device is asked for 44100 Hz
 * (obs-rust/obs-studio#6178, upstream obsproject/obs-studio#13867). */

static void test_obs_rate_is_requested(void **state)
{
	(void)state;

	assert_int_equal(dshow_audio_sample_rate(44100), 44100);
	assert_int_equal(dshow_audio_sample_rate(48000), 48000);
}

static void test_no_obs_rate_keeps_device_default(void **state)
{
	(void)state;

	/* 0 means "device default" to libdshowcapture. */
	assert_int_equal(dshow_audio_sample_rate(0), 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_obs_rate_is_requested),
		cmocka_unit_test(test_no_obs_rate_keeps_device_default),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
