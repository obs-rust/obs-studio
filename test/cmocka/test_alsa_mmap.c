/* linux-alsa: Tier 2 cmocka tests for SND_PCM_ACCESS_MMAP_INTERLEAVED,
 * SND_PCM_ACCESS_MMAP_NONINTERLEAVED planar pass-through, fused S24_3LE
 * widening, and -EPIPE recovery (#6435); the restart of the device after an
 * overrun (#6718) and the legacy_rw setting at create (#6719).
 *
 * Wraps snd_pcm_type (returning SND_PCM_TYPE_HW), snd_pcm_avail_update,
 * snd_pcm_mmap_begin, snd_pcm_mmap_commit, and obs_source_output_audio so
 * plugins/linux-alsa/alsa-input.c.h runs its real mmap capture path in Linux
 * Tier 2 CI without a physical sound card. Never modifies existing C tests. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include <errno.h>
#include <string.h>
#include <alsa/asoundlib.h>
#include <obs-module.h>
#include <util/platform.h>
#include <util/threading.h>

extern struct obs_source_info alsa_input_capture;

const char *obs_module_text(const char *val)
{
	return val;
}

void __wrap_obs_source_set_async_compensation(obs_source_t *source, bool enable)
{
	(void)source;
	(void)enable;
}

#define TEST_FRAMES 6

static const uint32_t s24_values[TEST_FRAMES] = {0x7FFFFF, 0x800000, 0x000001, 0xFFFFFF, 0x123456, 0x000000};
static const int32_t expected_s32[TEST_FRAMES] = {INT32_MAX - 0xFF, INT32_MIN, 0x100, -0x100, 0x12345600, 0};

static bool test_planar_mode;
static bool inject_epipe_once;
static int epipe_recovered_count;

/* With model_run_state the fake device gives frames only while it runs, as
 * real hardware does: snd_pcm_recover() leaves it prepared, not running. */
static bool model_run_state;
static volatile bool running;
static volatile long start_count;
static bool fail_restart_once;

static bool access_requested;
static snd_pcm_access_t first_access;

static uint8_t mmap_interleaved_s24[TEST_FRAMES * 2 * 3];
static float mmap_planar_ch0[TEST_FRAMES];
static float mmap_planar_ch1[TEST_FRAMES];
static snd_pcm_channel_area_t fake_areas[2];

static pthread_mutex_t out_mutex = PTHREAD_MUTEX_INITIALIZER;
static volatile bool got_audio;
static enum audio_format got_format;
static uint32_t got_frames;
static int32_t got_s32[TEST_FRAMES * 2];
static float got_ch0[TEST_FRAMES];
static float got_ch1[TEST_FRAMES];

void __wrap_obs_source_output_audio(obs_source_t *source, const struct obs_source_audio *audio)
{
	(void)source;
	pthread_mutex_lock(&out_mutex);
	if (!got_audio && audio->frames >= TEST_FRAMES) {
		got_format = audio->format;
		got_frames = audio->frames;
		if (audio->format == AUDIO_FORMAT_32BIT && audio->data[0]) {
			memcpy(got_s32, audio->data[0], sizeof(got_s32));
		} else if (audio->format == AUDIO_FORMAT_FLOAT_PLANAR && audio->data[0] && audio->data[1]) {
			memcpy(got_ch0, audio->data[0], sizeof(got_ch0));
			memcpy(got_ch1, audio->data[1], sizeof(got_ch1));
		}
		os_atomic_set_bool(&got_audio, true);
	}
	pthread_mutex_unlock(&out_mutex);
}

snd_pcm_type_t __wrap_snd_pcm_type(snd_pcm_t *pcm)
{
	(void)pcm;
	return SND_PCM_TYPE_HW;
}

int __real_snd_pcm_hw_params_set_access(snd_pcm_t *pcm, snd_pcm_hw_params_t *params, snd_pcm_access_t access);
int __wrap_snd_pcm_hw_params_set_access(snd_pcm_t *pcm, snd_pcm_hw_params_t *params, snd_pcm_access_t access)
{
	if (!access_requested) {
		access_requested = true;
		first_access = access;
	}
	if (test_planar_mode && access == SND_PCM_ACCESS_MMAP_INTERLEAVED) {
		return -EINVAL;
	}
	return __real_snd_pcm_hw_params_set_access(pcm, params, access);
}

int __real_snd_pcm_hw_params_test_format(snd_pcm_t *pcm, snd_pcm_hw_params_t *params, snd_pcm_format_t val);
int __wrap_snd_pcm_hw_params_test_format(snd_pcm_t *pcm, snd_pcm_hw_params_t *params, snd_pcm_format_t val)
{
	if (test_planar_mode) {
		if (val != SND_PCM_FORMAT_FLOAT_LE) {
			return -EINVAL;
		}
	} else {
		if (val != SND_PCM_FORMAT_S24_3LE) {
			return -EINVAL;
		}
	}
	return __real_snd_pcm_hw_params_test_format(pcm, params, val);
}

snd_pcm_state_t __real_snd_pcm_state(snd_pcm_t *pcm);
snd_pcm_state_t __wrap_snd_pcm_state(snd_pcm_t *pcm)
{
	if (!model_run_state)
		return __real_snd_pcm_state(pcm);
	return os_atomic_load_bool(&running) ? SND_PCM_STATE_RUNNING : SND_PCM_STATE_PREPARED;
}

int __real_snd_pcm_start(snd_pcm_t *pcm);
int __wrap_snd_pcm_start(snd_pcm_t *pcm)
{
	if (!model_run_state)
		return __real_snd_pcm_start(pcm);
	if (os_atomic_inc_long(&start_count) == 2 && fail_restart_once)
		return -EPIPE;
	os_atomic_set_bool(&running, true);
	return 0;
}

int __real_snd_pcm_wait(snd_pcm_t *pcm, int timeout);
int __wrap_snd_pcm_wait(snd_pcm_t *pcm, int timeout)
{
	if (!model_run_state)
		return __real_snd_pcm_wait(pcm, timeout);
	os_sleep_ms(10);
	return 0;
}

snd_pcm_sframes_t __wrap_snd_pcm_avail_update(snd_pcm_t *pcm)
{
	(void)pcm;
	if (model_run_state && !os_atomic_load_bool(&running))
		return 0;
	if (inject_epipe_once) {
		inject_epipe_once = false;
		return -EPIPE;
	}
	return TEST_FRAMES;
}

int __wrap_snd_pcm_recover(snd_pcm_t *pcm, int err, int silent)
{
	(void)pcm;
	(void)silent;
	if (err == -EPIPE) {
		epipe_recovered_count++;
		os_atomic_set_bool(&running, false);
		return 0;
	}
	return err;
}

int __wrap_snd_pcm_mmap_begin(snd_pcm_t *pcm, const snd_pcm_channel_area_t **areas, snd_pcm_uframes_t *offset,
			      snd_pcm_uframes_t *frames)
{
	(void)pcm;
	*offset = 0;
	if (*frames > TEST_FRAMES) {
		*frames = TEST_FRAMES;
	}
	if (test_planar_mode) {
		fake_areas[0].addr = mmap_planar_ch0;
		fake_areas[0].first = 0;
		fake_areas[0].step = 32;
		fake_areas[1].addr = mmap_planar_ch1;
		fake_areas[1].first = 0;
		fake_areas[1].step = 32;
	} else {
		fake_areas[0].addr = mmap_interleaved_s24;
		fake_areas[0].first = 0;
		fake_areas[0].step = 48; /* 2 channels * 24 bits */
		fake_areas[1] = fake_areas[0];
	}
	*areas = fake_areas;
	return 0;
}

snd_pcm_sframes_t __wrap_snd_pcm_mmap_commit(snd_pcm_t *pcm, snd_pcm_uframes_t offset, snd_pcm_uframes_t frames)
{
	(void)pcm;
	(void)offset;
	os_sleep_ms(20);
	return (snd_pcm_sframes_t)frames;
}

static void run_capture(bool legacy_rw)
{
	access_requested = false;
	os_atomic_set_bool(&running, false);
	os_atomic_store_long(&start_count, 0);

	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "device_id", "__custom__");
	obs_data_set_string(settings, "custom_pcm", "null");
	obs_data_set_int(settings, "rate", 48000);
	obs_data_set_bool(settings, "legacy_rw", legacy_rw);

	void *ctx = alsa_input_capture.create(settings, (obs_source_t *)0x1);
	assert_non_null(ctx);

	for (int i = 0; i < 200 && !os_atomic_load_bool(&got_audio); i++) {
		os_sleep_ms(10);
	}

	alsa_input_capture.destroy(ctx);
	obs_data_release(settings);
}

static void run_capture_until_audio(void)
{
	run_capture(false);
}

static void test_mmap_interleaved_s24_3le_and_epipe_recovery(void **state)
{
	(void)state;
	test_planar_mode = false;
	inject_epipe_once = true;
	epipe_recovered_count = 0;
	os_atomic_set_bool(&got_audio, false);
	memset(got_s32, 0, sizeof(got_s32));

	uint8_t *p = mmap_interleaved_s24;
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		uint32_t v = s24_values[f];
		for (int ch = 0; ch < 2; ch++) {
			*p++ = (uint8_t)v;
			*p++ = (uint8_t)(v >> 8);
			*p++ = (uint8_t)(v >> 16);
		}
	}

	run_capture_until_audio();

	assert_true(os_atomic_load_bool(&got_audio));
	assert_int_equal(epipe_recovered_count, 1);
	assert_int_equal(got_format, AUDIO_FORMAT_32BIT);
	assert_int_equal(got_frames, TEST_FRAMES);
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		assert_int_equal(got_s32[2 * f], expected_s32[f]);
		assert_int_equal(got_s32[2 * f + 1], expected_s32[f]);
	}
}

static void test_mmap_noninterleaved_planar_passthrough(void **state)
{
	(void)state;
	test_planar_mode = true;
	inject_epipe_once = false;
	os_atomic_set_bool(&got_audio, false);
	memset(got_ch0, 0, sizeof(got_ch0));
	memset(got_ch1, 0, sizeof(got_ch1));

	for (size_t f = 0; f < TEST_FRAMES; f++) {
		mmap_planar_ch0[f] = (float)(f + 1) * 0.1f;
		mmap_planar_ch1[f] = -(float)(f + 1) * 0.1f;
	}

	run_capture_until_audio();

	assert_true(os_atomic_load_bool(&got_audio));
	assert_int_equal(got_format, AUDIO_FORMAT_FLOAT_PLANAR);
	assert_int_equal(got_frames, TEST_FRAMES);
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		assert_true(got_ch0[f] == mmap_planar_ch0[f]);
		assert_true(got_ch1[f] == mmap_planar_ch1[f]);
	}
}

static void run_overrun(bool fail_restart)
{
	test_planar_mode = false;
	inject_epipe_once = true;
	epipe_recovered_count = 0;
	fail_restart_once = fail_restart;
	model_run_state = true;
	os_atomic_set_bool(&got_audio, false);

	run_capture_until_audio();

	model_run_state = false;
	fail_restart_once = false;
}

/* #6718: the overrun comes before the first frames, so every frame that
 * reaches OBS is from after the recovery. */
static void test_mmap_starts_again_after_an_overrun(void **state)
{
	(void)state;
	run_overrun(false);

	assert_int_equal(epipe_recovered_count, 1);
	assert_true(os_atomic_load_bool(&got_audio));
	assert_int_equal(os_atomic_load_long(&start_count), 2);
}

static void test_mmap_recovers_when_the_restart_fails(void **state)
{
	(void)state;
	run_overrun(true);

	assert_int_equal(epipe_recovered_count, 2);
	assert_true(os_atomic_load_bool(&got_audio));
	assert_int_equal(os_atomic_load_long(&start_count), 3);
}

/* #6719 */
static void test_legacy_rw_applies_at_create(void **state)
{
	(void)state;
	test_planar_mode = false;
	inject_epipe_once = false;

	/* The access mode is asked for in create: no need to wait for audio. */
	os_atomic_set_bool(&got_audio, true);
	run_capture(true);
	assert_true(access_requested);
	assert_int_equal(first_access, SND_PCM_ACCESS_RW_INTERLEAVED);

	run_capture(false);
	assert_int_equal(first_access, SND_PCM_ACCESS_MMAP_INTERLEAVED);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_mmap_interleaved_s24_3le_and_epipe_recovery),
		cmocka_unit_test(test_mmap_noninterleaved_planar_passthrough),
		cmocka_unit_test(test_mmap_starts_again_after_an_overrun),
		cmocka_unit_test(test_mmap_recovers_when_the_restart_fails),
		cmocka_unit_test(test_legacy_rw_applies_at_create),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
