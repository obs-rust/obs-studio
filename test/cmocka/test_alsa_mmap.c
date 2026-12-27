/* linux-alsa: Tier 2 cmocka tests for SND_PCM_ACCESS_MMAP_INTERLEAVED,
 * SND_PCM_ACCESS_MMAP_NONINTERLEAVED planar pass-through, fused S24_3LE
 * widening, and -EPIPE recovery (#6435); the restart of the device after an
 * overrun (#6718); the legacy_rw setting at create (#6719); channel area
 * stride/packing validation, repacking, and multi-period backlog timestamp
 * spacing (#8113).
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
#include <util/util_uint64.h>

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
#define TEST_OFFSET 2
#define TEST_RING_FRAMES (TEST_OFFSET + TEST_FRAMES)
#define BACKLOG_CHUNK_FRAMES 960
#define BACKLOG_WARMUP_CHUNKS 5

static const uint32_t s24_values[TEST_FRAMES] = {0x7FFFFF, 0x800000, 0x000001, 0xFFFFFF, 0x123456, 0x000000};
static const int32_t expected_s32[TEST_FRAMES] = {INT32_MAX - 0xFF, INT32_MIN, 0x100, -0x100, 0x12345600, 0};

enum test_layout_mode {
	LAYOUT_PACKED = 0,
	LAYOUT_STRIDED_INTERLEAVED_FLOAT,
	LAYOUT_NONCONTIGUOUS_INTERLEAVED_FLOAT,
	LAYOUT_STRIDED_INTERLEAVED_S24,
	LAYOUT_STRIDED_PLANAR_FLOAT,
	LAYOUT_STRIDED_PLANAR_S24,
	LAYOUT_INVALID_SUBBYTE_THEN_PACKED,
	LAYOUT_BACKLOG_INTERLEAVED_FLOAT,
};

static bool test_planar_mode;
static snd_pcm_format_t test_format = SND_PCM_FORMAT_S24_3LE;
static enum test_layout_mode test_layout = LAYOUT_PACKED;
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
static float mmap_interleaved_f32[TEST_RING_FRAMES * 2];
static float mmap_strided_interleaved_f32[TEST_RING_FRAMES * 4];
static uint8_t mmap_strided_interleaved_s24[TEST_RING_FRAMES * 12];
static float mmap_planar_ch0[TEST_FRAMES];
static float mmap_planar_ch1[TEST_FRAMES];
static float mmap_strided_planar_ch0[TEST_RING_FRAMES * 2];
static float mmap_strided_planar_ch1[TEST_RING_FRAMES * 2];
static uint8_t mmap_strided_planar_s24_ch0[TEST_RING_FRAMES * 4];
static uint8_t mmap_strided_planar_s24_ch1[TEST_RING_FRAMES * 4];
static float mmap_backlog_f32[BACKLOG_CHUNK_FRAMES * 2];
static snd_pcm_channel_area_t fake_areas[2];

static pthread_mutex_t out_mutex = PTHREAD_MUTEX_INITIALIZER;
static volatile bool got_audio;
static enum audio_format got_format;
static uint32_t got_frames;
static const uint8_t *got_data_ptr[2];
static int32_t got_s32[TEST_FRAMES * 2];
static int32_t got_s32_ch0[TEST_FRAMES];
static int32_t got_s32_ch1[TEST_FRAMES];
static float got_interleaved_f32[TEST_FRAMES * 2];
static float got_ch0[TEST_FRAMES];
static float got_ch1[TEST_FRAMES];

/* Invalid area layout test state (#8113). */
static int invalid_area_commits;
static bool invalid_area_active;
static bool invalid_area_emitted;

/* Multi-period backlog test state (#8113). */
static int backlog_warmup_seen;
static snd_pcm_uframes_t backlog_remaining;
static bool backlog_active;
static uint64_t backlog_cur_w_begin;
static int backlog_captured;
static uint32_t backlog_frames[2];
static uint64_t backlog_ts[2];
static uint64_t backlog_w_begin[2];
static uint64_t backlog_w_out[2];

static void reset_test_state(bool planar, snd_pcm_format_t format, enum test_layout_mode layout)
{
	test_planar_mode = planar;
	test_format = format;
	test_layout = layout;
	inject_epipe_once = false;
	epipe_recovered_count = 0;
	model_run_state = false;
	fail_restart_once = false;
	os_atomic_set_bool(&got_audio, false);
	got_format = AUDIO_FORMAT_UNKNOWN;
	got_frames = 0;
	got_data_ptr[0] = NULL;
	got_data_ptr[1] = NULL;
	memset(got_s32, 0, sizeof(got_s32));
	memset(got_s32_ch0, 0, sizeof(got_s32_ch0));
	memset(got_s32_ch1, 0, sizeof(got_s32_ch1));
	memset(got_interleaved_f32, 0, sizeof(got_interleaved_f32));
	memset(got_ch0, 0, sizeof(got_ch0));
	memset(got_ch1, 0, sizeof(got_ch1));
	invalid_area_commits = 0;
	invalid_area_active = false;
	invalid_area_emitted = false;
	backlog_warmup_seen = 0;
	backlog_remaining = 0;
	backlog_active = false;
	backlog_cur_w_begin = 0;
	backlog_captured = 0;
	memset(backlog_frames, 0, sizeof(backlog_frames));
	memset(backlog_ts, 0, sizeof(backlog_ts));
	memset(backlog_w_begin, 0, sizeof(backlog_w_begin));
	memset(backlog_w_out, 0, sizeof(backlog_w_out));
}

void __wrap_obs_source_output_audio(obs_source_t *source, const struct obs_source_audio *audio)
{
	(void)source;
	const uint64_t now = os_gettime_ns();
	pthread_mutex_lock(&out_mutex);
	if (test_layout == LAYOUT_BACKLOG_INTERLEAVED_FLOAT) {
		if (!backlog_active) {
			backlog_warmup_seen++;
		} else if (backlog_captured < 2) {
			backlog_frames[backlog_captured] = audio->frames;
			backlog_ts[backlog_captured] = audio->timestamp;
			backlog_w_begin[backlog_captured] = backlog_cur_w_begin;
			backlog_w_out[backlog_captured] = now;
			backlog_captured++;
			if (backlog_captured == 2)
				os_atomic_set_bool(&got_audio, true);
		}
		pthread_mutex_unlock(&out_mutex);
		return;
	}
	if (test_layout == LAYOUT_INVALID_SUBBYTE_THEN_PACKED) {
		if (invalid_area_active) {
			invalid_area_emitted = true;
			pthread_mutex_unlock(&out_mutex);
			return;
		}
		if (invalid_area_commits < 33) {
			/* Ignore warmup frames before the invalid window. */
			pthread_mutex_unlock(&out_mutex);
			return;
		}
	}
	if (!got_audio && audio->frames >= TEST_FRAMES) {
		got_format = audio->format;
		got_frames = audio->frames;
		got_data_ptr[0] = audio->data[0];
		got_data_ptr[1] = audio->data[1];
		if (audio->format == AUDIO_FORMAT_32BIT && audio->data[0]) {
			memcpy(got_s32, audio->data[0], sizeof(got_s32));
		} else if (audio->format == AUDIO_FORMAT_32BIT_PLANAR && audio->data[0] && audio->data[1]) {
			memcpy(got_s32_ch0, audio->data[0], sizeof(got_s32_ch0));
			memcpy(got_s32_ch1, audio->data[1], sizeof(got_s32_ch1));
		} else if (audio->format == AUDIO_FORMAT_FLOAT && audio->data[0]) {
			memcpy(got_interleaved_f32, audio->data[0], sizeof(got_interleaved_f32));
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
	if (val != test_format) {
		return -EINVAL;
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
	if (test_layout == LAYOUT_BACKLOG_INTERLEAVED_FLOAT) {
		pthread_mutex_lock(&out_mutex);
		if (!backlog_active && backlog_warmup_seen >= BACKLOG_WARMUP_CHUNKS) {
			backlog_active = true;
			backlog_remaining = BACKLOG_CHUNK_FRAMES * 2;
		}
		snd_pcm_sframes_t ret = backlog_active ? (snd_pcm_sframes_t)backlog_remaining : TEST_FRAMES;
		pthread_mutex_unlock(&out_mutex);
		return ret;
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
	if (test_layout == LAYOUT_BACKLOG_INTERLEAVED_FLOAT) {
		*offset = 0;
		pthread_mutex_lock(&out_mutex);
		const bool active = backlog_active;
		if (active) {
			if (*frames > BACKLOG_CHUNK_FRAMES)
				*frames = BACKLOG_CHUNK_FRAMES;
			backlog_cur_w_begin = os_gettime_ns();
		} else if (*frames > TEST_FRAMES) {
			*frames = TEST_FRAMES;
		}
		pthread_mutex_unlock(&out_mutex);
		fake_areas[0].addr = mmap_backlog_f32;
		fake_areas[0].first = 0;
		fake_areas[0].step = 64;
		fake_areas[1].addr = mmap_backlog_f32;
		fake_areas[1].first = 32;
		fake_areas[1].step = 64;
		*areas = fake_areas;
		return 0;
	}

	*offset = 0;
	if (*frames > TEST_FRAMES) {
		*frames = TEST_FRAMES;
	}
	switch (test_layout) {
	case LAYOUT_STRIDED_INTERLEAVED_FLOAT:
		*offset = TEST_OFFSET;
		fake_areas[0].addr = mmap_strided_interleaved_f32;
		fake_areas[0].first = 0;
		fake_areas[0].step = 128; /* 4 floats per frame; ch0 at +0, ch1 at +8 bytes */
		fake_areas[1].addr = mmap_strided_interleaved_f32;
		fake_areas[1].first = 64;
		fake_areas[1].step = 128;
		break;
	case LAYOUT_NONCONTIGUOUS_INTERLEAVED_FLOAT:
		*offset = TEST_OFFSET;
		/* step == channels * physical_width == 64, same addr, but swapped
		 * channel offsets (areas[1].first != areas[0].first + 32). */
		fake_areas[0].addr = mmap_interleaved_f32;
		fake_areas[0].first = 32;
		fake_areas[0].step = 64;
		fake_areas[1].addr = mmap_interleaved_f32;
		fake_areas[1].first = 0;
		fake_areas[1].step = 64;
		break;
	case LAYOUT_INVALID_SUBBYTE_THEN_PACKED:
		*offset = TEST_OFFSET;
		pthread_mutex_lock(&out_mutex);
		/* Emit valid warmup frames for the first 28 commits (~560 ms,
		 * past STARTUP_TIMEOUT_NS), then 5 invalid sub-byte-aligned
		 * frames (must be skipped), then valid packed frames. */
		if (invalid_area_commits >= 28 && invalid_area_commits < 33) {
			invalid_area_active = true;
			fake_areas[0].addr = mmap_interleaved_f32;
			fake_areas[0].first = 4; /* not byte-aligned */
			fake_areas[0].step = 64;
			fake_areas[1].addr = mmap_interleaved_f32;
			fake_areas[1].first = 36;
			fake_areas[1].step = 64;
		} else {
			invalid_area_active = false;
			fake_areas[0].addr = mmap_interleaved_f32;
			fake_areas[0].first = 0;
			fake_areas[0].step = 64;
			fake_areas[1].addr = mmap_interleaved_f32;
			fake_areas[1].first = 32;
			fake_areas[1].step = 64;
		}
		pthread_mutex_unlock(&out_mutex);
		break;
	case LAYOUT_STRIDED_INTERLEAVED_S24:
		*offset = TEST_OFFSET;
		fake_areas[0].addr = mmap_strided_interleaved_s24;
		fake_areas[0].first = 0;
		fake_areas[0].step = 96; /* 12 bytes per frame; ch0 at +0, ch1 at +6 bytes */
		fake_areas[1].addr = mmap_strided_interleaved_s24;
		fake_areas[1].first = 48;
		fake_areas[1].step = 96;
		break;
	case LAYOUT_STRIDED_PLANAR_FLOAT:
		*offset = TEST_OFFSET;
		fake_areas[0].addr = mmap_strided_planar_ch0;
		fake_areas[0].first = 0;
		fake_areas[0].step = 64; /* 8 bytes per sample (4-byte float + 4-byte pad) */
		fake_areas[1].addr = mmap_strided_planar_ch1;
		fake_areas[1].first = 0;
		fake_areas[1].step = 64;
		break;
	case LAYOUT_STRIDED_PLANAR_S24:
		*offset = TEST_OFFSET;
		fake_areas[0].addr = mmap_strided_planar_s24_ch0;
		fake_areas[0].first = 0;
		fake_areas[0].step = 32; /* 4 bytes per sample (3-byte S24_3LE + 1-byte pad) */
		fake_areas[1].addr = mmap_strided_planar_s24_ch1;
		fake_areas[1].first = 0;
		fake_areas[1].step = 32;
		break;
	case LAYOUT_PACKED:
	default:
		if (test_planar_mode) {
			fake_areas[0].addr = mmap_planar_ch0;
			fake_areas[0].first = 0;
			fake_areas[0].step = 32;
			fake_areas[1].addr = mmap_planar_ch1;
			fake_areas[1].first = 0;
			fake_areas[1].step = 32;
		} else if (test_format == SND_PCM_FORMAT_FLOAT_LE) {
			*offset = TEST_OFFSET;
			fake_areas[0].addr = mmap_interleaved_f32;
			fake_areas[0].first = 0;
			fake_areas[0].step = 64; /* 2 channels * 32 bits */
			fake_areas[1].addr = mmap_interleaved_f32;
			fake_areas[1].first = 32;
			fake_areas[1].step = 64;
		} else {
			fake_areas[0].addr = mmap_interleaved_s24;
			fake_areas[0].first = 0;
			fake_areas[0].step = 48; /* 2 channels * 24 bits */
			fake_areas[1].addr = mmap_interleaved_s24;
			fake_areas[1].first = 24;
			fake_areas[1].step = 48;
		}
		break;
	}
	*areas = fake_areas;
	return 0;
}

snd_pcm_sframes_t __wrap_snd_pcm_mmap_commit(snd_pcm_t *pcm, snd_pcm_uframes_t offset, snd_pcm_uframes_t frames)
{
	(void)pcm;
	(void)offset;
	if (test_layout == LAYOUT_BACKLOG_INTERLEAVED_FLOAT) {
		pthread_mutex_lock(&out_mutex);
		const bool active = backlog_active;
		if (active) {
			if (frames >= backlog_remaining)
				backlog_remaining = 0;
			else
				backlog_remaining -= frames;
		}
		pthread_mutex_unlock(&out_mutex);
		/* During backlog drain, commit returns immediately without
		 * sleeping so back-to-back periods drain immediately as on
		 * real ALSA hardware. */
		if (active)
			return (snd_pcm_sframes_t)frames;
	}
	if (test_layout == LAYOUT_INVALID_SUBBYTE_THEN_PACKED) {
		pthread_mutex_lock(&out_mutex);
		invalid_area_commits++;
		pthread_mutex_unlock(&out_mutex);
	}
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
	reset_test_state(false, SND_PCM_FORMAT_S24_3LE, LAYOUT_PACKED);
	inject_epipe_once = true;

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
	reset_test_state(true, SND_PCM_FORMAT_FLOAT_LE, LAYOUT_PACKED);

	for (size_t f = 0; f < TEST_FRAMES; f++) {
		mmap_planar_ch0[f] = (float)(f + 1) * 0.1f;
		mmap_planar_ch1[f] = -(float)(f + 1) * 0.1f;
	}

	run_capture_until_audio();

	assert_true(os_atomic_load_bool(&got_audio));
	assert_int_equal(got_format, AUDIO_FORMAT_FLOAT_PLANAR);
	assert_int_equal(got_frames, TEST_FRAMES);
	assert_ptr_equal(got_data_ptr[0], (const uint8_t *)mmap_planar_ch0);
	assert_ptr_equal(got_data_ptr[1], (const uint8_t *)mmap_planar_ch1);
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		assert_true(got_ch0[f] == mmap_planar_ch0[f]);
		assert_true(got_ch1[f] == mmap_planar_ch1[f]);
	}
}

static void run_overrun(bool fail_restart)
{
	reset_test_state(false, SND_PCM_FORMAT_S24_3LE, LAYOUT_PACKED);
	inject_epipe_once = true;
	fail_restart_once = fail_restart;
	model_run_state = true;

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
	reset_test_state(false, SND_PCM_FORMAT_S24_3LE, LAYOUT_PACKED);

	/* The access mode is asked for in create: no need to wait for audio. */
	os_atomic_set_bool(&got_audio, true);
	run_capture(true);
	assert_true(access_requested);
	assert_int_equal(first_access, SND_PCM_ACCESS_RW_INTERLEAVED);

	run_capture(false);
	assert_int_equal(first_access, SND_PCM_ACCESS_MMAP_INTERLEAVED);
}

/* #8113: tightly packed interleaved FLOAT_LE keeps the zero-copy fast path. */
static void test_mmap_interleaved_packed_float_zerocopy(void **state)
{
	(void)state;
	reset_test_state(false, SND_PCM_FORMAT_FLOAT_LE, LAYOUT_PACKED);

	for (size_t i = 0; i < TEST_RING_FRAMES * 2; i++)
		mmap_interleaved_f32[i] = 777.0f;
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		mmap_interleaved_f32[(TEST_OFFSET + f) * 2] = (float)(f + 1) * 0.25f;
		mmap_interleaved_f32[(TEST_OFFSET + f) * 2 + 1] = -(float)(f + 1) * 0.5f;
	}

	run_capture_until_audio();

	assert_true(os_atomic_load_bool(&got_audio));
	assert_int_equal(got_format, AUDIO_FORMAT_FLOAT);
	assert_int_equal(got_frames, TEST_FRAMES);
	assert_ptr_equal(got_data_ptr[0], (const uint8_t *)&mmap_interleaved_f32[TEST_OFFSET * 2]);
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		assert_true(got_interleaved_f32[2 * f] == (float)(f + 1) * 0.25f);
		assert_true(got_interleaved_f32[2 * f + 1] == -(float)(f + 1) * 0.5f);
	}
}

/* #8113: strided/padded interleaved FLOAT_LE repacks cleanly instead of
 * handing raw strided mmap pointers to OBS. */
static void test_mmap_interleaved_strided_float_repacks(void **state)
{
	(void)state;
	reset_test_state(false, SND_PCM_FORMAT_FLOAT_LE, LAYOUT_STRIDED_INTERLEAVED_FLOAT);

	for (size_t i = 0; i < TEST_RING_FRAMES * 4; i++)
		mmap_strided_interleaved_f32[i] = 777.0f;
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		float *frame = &mmap_strided_interleaved_f32[(TEST_OFFSET + f) * 4];
		frame[0] = (float)(f + 1) * 0.25f;
		frame[1] = 999.0f; /* padding */
		frame[2] = -(float)(f + 1) * 0.5f;
		frame[3] = -999.0f; /* padding */
	}

	run_capture_until_audio();

	assert_true(os_atomic_load_bool(&got_audio));
	assert_int_equal(got_format, AUDIO_FORMAT_FLOAT);
	assert_int_equal(got_frames, TEST_FRAMES);
	assert_ptr_not_equal(got_data_ptr[0], (const uint8_t *)&mmap_strided_interleaved_f32[TEST_OFFSET * 4]);
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		assert_true(got_interleaved_f32[2 * f] == (float)(f + 1) * 0.25f);
		assert_true(got_interleaved_f32[2 * f + 1] == -(float)(f + 1) * 0.5f);
	}
}

/* #8113: strided/padded interleaved S24_3LE widens respecting areas[ch].first
 * and areas[ch].step. */
static void test_mmap_interleaved_strided_s24_3le_widens(void **state)
{
	(void)state;
	reset_test_state(false, SND_PCM_FORMAT_S24_3LE, LAYOUT_STRIDED_INTERLEAVED_S24);

	memset(mmap_strided_interleaved_s24, 0xCC, sizeof(mmap_strided_interleaved_s24));
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		uint8_t *frame = &mmap_strided_interleaved_s24[(TEST_OFFSET + f) * 12];
		const uint32_t v0 = s24_values[f];
		const uint32_t v1 = s24_values[TEST_FRAMES - 1 - f];
		frame[0] = (uint8_t)v0;
		frame[1] = (uint8_t)(v0 >> 8);
		frame[2] = (uint8_t)(v0 >> 16);
		frame[3] = 0xAA;
		frame[4] = 0x55;
		frame[5] = 0xCC;
		frame[6] = (uint8_t)v1;
		frame[7] = (uint8_t)(v1 >> 8);
		frame[8] = (uint8_t)(v1 >> 16);
		frame[9] = 0xDE;
		frame[10] = 0xAD;
		frame[11] = 0xBE;
	}

	run_capture_until_audio();

	assert_true(os_atomic_load_bool(&got_audio));
	assert_int_equal(got_format, AUDIO_FORMAT_32BIT);
	assert_int_equal(got_frames, TEST_FRAMES);
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		assert_int_equal(got_s32[2 * f], expected_s32[f]);
		assert_int_equal(got_s32[2 * f + 1], expected_s32[TEST_FRAMES - 1 - f]);
	}
}

/* #8113: strided/padded non-interleaved FLOAT_LE repacks each plane cleanly. */
static void test_mmap_noninterleaved_strided_float_repacks(void **state)
{
	(void)state;
	reset_test_state(true, SND_PCM_FORMAT_FLOAT_LE, LAYOUT_STRIDED_PLANAR_FLOAT);

	for (size_t i = 0; i < TEST_RING_FRAMES * 2; i++) {
		mmap_strided_planar_ch0[i] = 888.0f;
		mmap_strided_planar_ch1[i] = -888.0f;
	}
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		mmap_strided_planar_ch0[(TEST_OFFSET + f) * 2] = (float)(f + 1) * 0.1f;
		mmap_strided_planar_ch1[(TEST_OFFSET + f) * 2] = -(float)(f + 1) * 0.2f;
	}

	run_capture_until_audio();

	assert_true(os_atomic_load_bool(&got_audio));
	assert_int_equal(got_format, AUDIO_FORMAT_FLOAT_PLANAR);
	assert_int_equal(got_frames, TEST_FRAMES);
	assert_ptr_not_equal(got_data_ptr[0], (const uint8_t *)&mmap_strided_planar_ch0[TEST_OFFSET * 2]);
	assert_ptr_not_equal(got_data_ptr[1], (const uint8_t *)&mmap_strided_planar_ch1[TEST_OFFSET * 2]);
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		assert_true(got_ch0[f] == (float)(f + 1) * 0.1f);
		assert_true(got_ch1[f] == -(float)(f + 1) * 0.2f);
	}
}

/* #8113: strided/padded non-interleaved S24_3LE widens stepping by step/8. */
static void test_mmap_noninterleaved_strided_s24_3le_widens(void **state)
{
	(void)state;
	reset_test_state(true, SND_PCM_FORMAT_S24_3LE, LAYOUT_STRIDED_PLANAR_S24);

	memset(mmap_strided_planar_s24_ch0, 0xAA, sizeof(mmap_strided_planar_s24_ch0));
	memset(mmap_strided_planar_s24_ch1, 0x55, sizeof(mmap_strided_planar_s24_ch1));
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		uint8_t *p0 = &mmap_strided_planar_s24_ch0[(TEST_OFFSET + f) * 4];
		uint8_t *p1 = &mmap_strided_planar_s24_ch1[(TEST_OFFSET + f) * 4];
		const uint32_t v0 = s24_values[f];
		const uint32_t v1 = s24_values[TEST_FRAMES - 1 - f];
		p0[0] = (uint8_t)v0;
		p0[1] = (uint8_t)(v0 >> 8);
		p0[2] = (uint8_t)(v0 >> 16);
		p0[3] = 0xAA;
		p1[0] = (uint8_t)v1;
		p1[1] = (uint8_t)(v1 >> 8);
		p1[2] = (uint8_t)(v1 >> 16);
		p1[3] = 0x55;
	}

	run_capture_until_audio();

	assert_true(os_atomic_load_bool(&got_audio));
	assert_int_equal(got_format, AUDIO_FORMAT_32BIT_PLANAR);
	assert_int_equal(got_frames, TEST_FRAMES);
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		assert_int_equal(got_s32_ch0[f], expected_s32[f]);
		assert_int_equal(got_s32_ch1[f], expected_s32[TEST_FRAMES - 1 - f]);
	}
}

/* #8113: non-contiguous/swapped channel offsets in interleaved mode cannot use
 * zero-copy even when step == channels * physical_width; must repack. */
static void test_mmap_interleaved_noncontiguous_channels_repacks(void **state)
{
	(void)state;
	reset_test_state(false, SND_PCM_FORMAT_FLOAT_LE, LAYOUT_NONCONTIGUOUS_INTERLEAVED_FLOAT);

	for (size_t i = 0; i < TEST_RING_FRAMES * 2; i++)
		mmap_interleaved_f32[i] = 777.0f;
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		/* Slot 0 (first=0) holds ch1, slot 1 (first=32) holds ch0. */
		mmap_interleaved_f32[(TEST_OFFSET + f) * 2] = -(float)(f + 1) * 0.5f;
		mmap_interleaved_f32[(TEST_OFFSET + f) * 2 + 1] = (float)(f + 1) * 0.25f;
	}

	run_capture_until_audio();

	assert_true(os_atomic_load_bool(&got_audio));
	assert_int_equal(got_format, AUDIO_FORMAT_FLOAT);
	assert_int_equal(got_frames, TEST_FRAMES);
	for (size_t f = 0; f < TEST_FRAMES; f++) {
		assert_true(got_interleaved_f32[2 * f] == (float)(f + 1) * 0.25f);
		assert_true(got_interleaved_f32[2 * f + 1] == -(float)(f + 1) * 0.5f);
	}
}

/* #8113: invalid sub-byte-aligned channel areas are skipped instead of
 * emitting corrupted audio, and capture continues cleanly on valid areas. */
static void test_mmap_invalid_subbyte_area_skipped(void **state)
{
	(void)state;
	reset_test_state(false, SND_PCM_FORMAT_FLOAT_LE, LAYOUT_INVALID_SUBBYTE_THEN_PACKED);

	for (size_t f = 0; f < TEST_FRAMES; f++) {
		mmap_interleaved_f32[(TEST_OFFSET + f) * 2] = (float)(f + 1) * 0.25f;
		mmap_interleaved_f32[(TEST_OFFSET + f) * 2 + 1] = -(float)(f + 1) * 0.5f;
	}

	run_capture_until_audio();

	assert_true(os_atomic_load_bool(&got_audio));
	assert_false(invalid_area_emitted);
	assert_int_equal(got_format, AUDIO_FORMAT_FLOAT);
	assert_int_equal(got_frames, TEST_FRAMES);
}

/* #8113: draining a 2-period backlog spaces timestamps by
 * frames_to_ns(frames, rate) instead of stamping both near now - 1 period. */
static void test_mmap_backlog_two_period_timestamps_spaced(void **state)
{
	(void)state;
	reset_test_state(false, SND_PCM_FORMAT_FLOAT_LE, LAYOUT_BACKLOG_INTERLEAVED_FLOAT);
	memset(mmap_backlog_f32, 0, sizeof(mmap_backlog_f32));

	run_capture_until_audio();

	assert_true(os_atomic_load_bool(&got_audio));
	assert_int_equal(backlog_captured, 2);
	assert_true(backlog_frames[0] > 0);
	assert_true(backlog_ts[1] > backlog_ts[0]);

	const uint64_t expected_step_ns = util_mul_div64((uint64_t)backlog_frames[0], 1000000000ULL, 48000);
	const uint64_t ts_delta = backlog_ts[1] - backlog_ts[0];
	const uint64_t min_wall_gap = backlog_w_begin[1] > backlog_w_out[0] ? backlog_w_begin[1] - backlog_w_out[0] : 0;
	const uint64_t max_wall_span = backlog_w_out[1] - backlog_w_begin[0];

	assert_true(ts_delta + 2 >= min_wall_gap + expected_step_ns);
	assert_true(ts_delta <= max_wall_span + expected_step_ns + 2);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_mmap_interleaved_s24_3le_and_epipe_recovery),
		cmocka_unit_test(test_mmap_noninterleaved_planar_passthrough),
		cmocka_unit_test(test_mmap_starts_again_after_an_overrun),
		cmocka_unit_test(test_mmap_recovers_when_the_restart_fails),
		cmocka_unit_test(test_legacy_rw_applies_at_create),
		cmocka_unit_test(test_mmap_interleaved_packed_float_zerocopy),
		cmocka_unit_test(test_mmap_interleaved_strided_float_repacks),
		cmocka_unit_test(test_mmap_interleaved_noncontiguous_channels_repacks),
		cmocka_unit_test(test_mmap_interleaved_strided_s24_3le_widens),
		cmocka_unit_test(test_mmap_noninterleaved_strided_float_repacks),
		cmocka_unit_test(test_mmap_noninterleaved_strided_s24_3le_widens),
		cmocka_unit_test(test_mmap_invalid_subbyte_area_skipped),
		cmocka_unit_test(test_mmap_backlog_two_period_timestamps_spaced),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
