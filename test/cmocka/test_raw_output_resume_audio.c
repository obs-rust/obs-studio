/*
 * Resuming a paused raw output must carry its audio on from the resume
 * point, whatever the output's sample format (#6502).
 *
 * A raw output that can pause (Custom Output (FFmpeg) is the one in tree)
 * gets its audio converted to its own format before audio_pause_check()
 * looks at it. When the resume point falls inside a buffer, the check cuts
 * the part before it off. It used to step the planes on by
 * cutoff * sizeof(float), as if the audio were still planar float, while
 * the frame count dropped by cutoff: for a mono 16-bit output the kept
 * audio started cutoff samples too late and the last cutoff samples were
 * read from past the end of the buffer, into the recording.
 *
 * The test registers an audio source that plays a ramp (each sample 8 above
 * the one before, as 16-bit values) on the program, records it through a
 * raw output converted to mono 16-bit, pauses and resumes it a few times,
 * and counts the places where the recorded ramp does not go on by 8. Each
 * resume may leave one (the paused stretch); anything more is audio from
 * the wrong place. Mixing needs core video, so the case runs under xvfb-run
 * and skips without a display.
 */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>
#include <util/util_uint64.h>

#define SOURCE_ID "test_raw_resume_ramp"
#define OUTPUT_ID "test_raw_resume_output"

#define W 64
#define H 64
#define RATE 48000
#define PACKET_FRAMES 1024
#define STEP 8
#define PAUSES 4
/* the source plays this long before the output starts, so the program
 * audio has settled */
#define SETTLE_FRAMES (RATE * 3 / 2)
/* frames the output records before the first pause and after each resume */
#define RECORD_FRAMES (RATE / 2)
#define PAUSE_MS 300
/* only turns a hang into a failure */
#define WAIT_MS 20000

const char *obs_module_text(const char *val)
{
	return val;
}

static bool obs_up;

/* ------------------------------------------------------------------------ */
/* the source: a ramp, in real time, stamped with the system clock */

struct ramp {
	obs_source_t *source;
	pthread_t thread;
	bool thread_started;
	volatile bool stop;
	volatile long frames;
	uint64_t max_late_ns; /* the latest packet, against its time; read it after ramp_stop() */
};

static void *ramp_thread(void *param)
{
	struct ramp *r = param;
	float buf[PACKET_FRAMES];

	const uint64_t packet_ns = util_mul_div64(PACKET_FRAMES, 1000000000ULL, RATE);
	const uint64_t t0 = os_gettime_ns();
	uint64_t packets = 0;

	while (!os_atomic_load_bool(&r->stop)) {
		uint64_t next_packet = t0 + packets * packet_ns;
		os_sleepto_ns(next_packet);

		for (size_t i = 0; i < PACKET_FRAMES; i++) {
			uint64_t n = packets * PACKET_FRAMES + i;
			int16_t value = (int16_t)(uint16_t)(n * STEP);
			buf[i] = (float)value / 32768.0f;
		}

		struct obs_source_audio audio = {
			.data = {(const uint8_t *)buf},
			.frames = PACKET_FRAMES,
			.speakers = SPEAKERS_MONO,
			.format = AUDIO_FORMAT_FLOAT,
			.samples_per_sec = RATE,
			.timestamp = next_packet,
		};
		const uint64_t now = os_gettime_ns();
		const uint64_t late_ns = now > next_packet ? now - next_packet : 0;
		if (late_ns > r->max_late_ns)
			r->max_late_ns = late_ns;
		obs_source_output_audio(r->source, &audio);
		os_atomic_set_long(&r->frames, (long)((packets + 1) * PACKET_FRAMES));
		packets++;
	}

	return NULL;
}

static const char *ramp_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "ramp";
}

static void *ramp_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	struct ramp *r = bzalloc(sizeof(*r));
	r->source = source;
	return r;
}

static void ramp_stop(struct ramp *r)
{
	if (!r->thread_started)
		return;
	os_atomic_set_bool(&r->stop, true);
	pthread_join(r->thread, NULL);
	r->thread_started = false;
}

static void ramp_destroy(void *data)
{
	struct ramp *r = data;
	ramp_stop(r);
	bfree(r);
}

static struct obs_source_info ramp_info = {
	.id = SOURCE_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = ramp_name,
	.create = ramp_create,
	.destroy = ramp_destroy,
};

/* ------------------------------------------------------------------------ */
/* the output: raw audio and video, can pause, records mono 16-bit */

struct recording {
	pthread_mutex_t mutex;
	bool have_prev;
	int16_t prev;
	long long frames;
	long long breaks;
	long long block_frames_wrong;
};

static struct recording rec;

static const char *output_name(void *type_data)
{
	UNUSED_PARAMETER(type_data);
	return "raw resume output";
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	UNUSED_PARAMETER(settings);
	return output;
}

static void output_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static bool output_start(void *data)
{
	return obs_output_begin_data_capture(data, 0);
}

static void output_stop(void *data, uint64_t ts)
{
	UNUSED_PARAMETER(ts);
	obs_output_end_data_capture(data);
}

static void output_raw_video(void *data, struct video_data *frame)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(frame);
}

static void output_raw_audio(void *data, struct audio_data *frames)
{
	UNUSED_PARAMETER(data);
	const int16_t *samples = (const int16_t *)frames->data[0];

	pthread_mutex_lock(&rec.mutex);
	if (frames->frames != PACKET_FRAMES)
		rec.block_frames_wrong++;
	for (uint32_t i = 0; i < frames->frames; i++) {
		int16_t value = samples[i];
		if (rec.have_prev && (uint16_t)((uint16_t)value - (uint16_t)rec.prev) != STEP)
			rec.breaks++;
		rec.prev = value;
		rec.have_prev = true;
	}
	rec.frames += frames->frames;
	pthread_mutex_unlock(&rec.mutex);
}

static struct obs_output_info output_info = {
	.id = OUTPUT_ID,
	.flags = OBS_OUTPUT_AV | OBS_OUTPUT_CAN_PAUSE,
	.get_name = output_name,
	.create = output_create,
	.destroy = output_destroy,
	.start = output_start,
	.stop = output_stop,
	.raw_video = output_raw_video,
	.raw_audio = output_raw_audio,
};

static long long recorded_frames(void)
{
	pthread_mutex_lock(&rec.mutex);
	long long frames = rec.frames;
	pthread_mutex_unlock(&rec.mutex);
	return frames;
}

/* Waits until the output has recorded @frames more than @from. */
static void wait_recorded(long long from, long long frames, const char *what)
{
	for (int ms = 0; ms < WAIT_MS; ms += 10) {
		if (recorded_frames() - from >= frames)
			return;
		os_sleep_ms(10);
	}
	fprintf(stderr, "%s: recorded only %lld of %lld frames in %d ms\n", what, recorded_frames() - from, frames,
		WAIT_MS);
	fail();
}

/* ------------------------------------------------------------------------ */

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);

	const char *display = getenv("DISPLAY");
	if (!display || !*display) {
		fprintf(stderr, "skipped: no display\n");
		return 0;
	}

	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "skipped: obs_startup failed\n");
		return 0;
	}

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = W,
		.base_height = H,
		.output_width = W,
		.output_height = H,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed\n");
		obs_shutdown();
		return 0;
	}

	struct obs_audio_info oai = {.samples_per_sec = RATE, .speakers = SPEAKERS_MONO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "skipped: obs_reset_audio failed\n");
		obs_shutdown();
		return 0;
	}

	obs_register_source(&ramp_info);
	obs_register_output(&output_info);
	pthread_mutex_init(&rec.mutex, NULL);

	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (obs_up) {
		obs_shutdown();
		pthread_mutex_destroy(&rec.mutex);
		obs_up = false;
	}
	return 0;
}

static obs_source_t *live;
static obs_output_t *out;

static int case_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (out) {
		obs_output_force_stop(out);
		obs_output_release(out);
		out = NULL;
	}
	if (live) {
		obs_set_output_source(0, NULL);
		struct ramp *r = obs_obj_get_data(live);
		if (r && r->source == live)
			ramp_stop(r);
		obs_source_remove(live);
		obs_source_release(live);
		live = NULL;
	}
	return 0;
}

/* May the case run again after too many breaks (#838)? libobs starts without
 * extra audio buffering, so a packet that comes more than one block late misses
 * its turn in the mix, on the C reference too. The hole adds about 1000 breaks,
 * but the source made it. Up to MAX_ATTEMPTS in total; with every packet on
 * time, or with a block of the wrong size, which no late packet explains, the
 * case fails at once. */
#define BLOCK_NS (PACKET_FRAMES * 1000000000ULL / RATE)
#define MAX_ATTEMPTS 3
static bool may_repeat(uint64_t late_ns, long long wrong_blocks, int attempt)
{
	return attempt < MAX_ATTEMPTS && late_ns > BLOCK_NS && !wrong_blocks;
}

/* Stops the source and reads how late it was, and the blocks of a wrong size. */
static void read_faults(struct ramp *r, uint64_t *late_ns, long long *wrong)
{
	ramp_stop(r);
	*late_ns = r->max_late_ns;
	pthread_mutex_lock(&rec.mutex);
	*wrong = rec.block_frames_wrong;
	pthread_mutex_unlock(&rec.mutex);
}

/* Records once. Returns whether the ramp was whole; late_ns and wrong tell
 * may_repeat() about a failure. */
static bool try_resume_keeps_ramp(uint64_t *late_ns, long long *wrong)
{
	live = obs_source_create(SOURCE_ID, "ramp", NULL, NULL);
	struct ramp *r = live ? obs_obj_get_data(live) : NULL;
	assert_non_null(r);
	assert_ptr_equal(r->source, live);

	obs_set_output_source(0, live);
	os_atomic_set_bool(&r->stop, false);
	assert_int_equal(pthread_create(&r->thread, NULL, ramp_thread, r), 0);
	r->thread_started = true;

	for (int ms = 0; os_atomic_load_long(&r->frames) < SETTLE_FRAMES; ms += 10) {
		if (ms >= WAIT_MS) {
			fprintf(stderr, "the source played only %ld frames\n", os_atomic_load_long(&r->frames));
			fail();
		}
		os_sleep_ms(10);
	}

	out = obs_output_create(OUTPUT_ID, "raw resume", NULL, NULL);
	assert_non_null(out);
	struct audio_convert_info conv = {
		.samples_per_sec = RATE,
		.format = AUDIO_FORMAT_16BIT,
		.speakers = SPEAKERS_MONO,
	};
	obs_output_set_audio_conversion(out, &conv);

	pthread_mutex_lock(&rec.mutex);
	rec.have_prev = false;
	rec.frames = rec.breaks = rec.block_frames_wrong = 0;
	pthread_mutex_unlock(&rec.mutex);

	assert_true(obs_output_start(out));
	wait_recorded(0, RECORD_FRAMES, "before the first pause");

	pthread_mutex_lock(&rec.mutex);
	long long breaks_before = rec.breaks;
	pthread_mutex_unlock(&rec.mutex);
	if (breaks_before) {
		fprintf(stderr, "the ramp broke %lld times before any pause\n", breaks_before);
		read_faults(r, late_ns, wrong);
		return false;
	}

	for (int i = 0; i < PAUSES; i++) {
		assert_true(obs_output_pause(out, true));
		os_sleep_ms(PAUSE_MS);
		long long at_resume = recorded_frames();
		assert_true(obs_output_pause(out, false));
		wait_recorded(at_resume, RECORD_FRAMES, "after a resume");
	}

	obs_output_stop(out);
	for (int ms = 0; obs_output_active(out); ms += 10) {
		assert_true(ms < WAIT_MS);
		os_sleep_ms(10);
	}

	pthread_mutex_lock(&rec.mutex);
	long long breaks = rec.breaks;
	long long frames = rec.frames;
	pthread_mutex_unlock(&rec.mutex);
	read_faults(r, late_ns, wrong);

	fprintf(stderr, "recorded %lld frames, %lld breaks in the ramp over %d resumes, source up to %.1f ms late\n",
		frames, breaks, PAUSES, (double)*late_ns / 1e6);
	assert_int_equal(*wrong, 0);
	return breaks <= PAUSES;
}

/* A mono 16-bit recording, paused and resumed PAUSES times, keeps the ramp
 * whole: at most one break per resume, none inside the resumed audio. */
static void test_mono_s16_resume_keeps_ramp(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up) {
		skip();
		return;
	}

	uint64_t late_ns = 0;
	long long wrong = 0;
	for (int attempt = 1; !try_resume_keeps_ramp(&late_ns, &wrong); attempt++) {
		if (!may_repeat(late_ns, wrong, attempt))
			fail();
		fprintf(stderr,
			"attempt %d of %d failed with the source up to %.1f ms late: the case runs again (#838)\n",
			attempt, MAX_ATTEMPTS, (double)late_ns / 1e6);
		case_teardown(NULL);
	}
}

/* The rule for a repeat, without video. */
static void only_a_late_source_runs_again(void **state)
{
	UNUSED_PARAMETER(state);
	assert_true(may_repeat(BLOCK_NS + 1, 0, 1));
	assert_true(may_repeat(5 * BLOCK_NS, 0, MAX_ATTEMPTS - 1));
	assert_false(may_repeat(0, 0, 1));
	assert_false(may_repeat(BLOCK_NS, 0, 1));
	assert_false(may_repeat(5 * BLOCK_NS, 1, 1));
	assert_false(may_repeat(5 * BLOCK_NS, 0, MAX_ATTEMPTS));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(only_a_late_source_runs_again),
		cmocka_unit_test_teardown(test_mono_s16_resume_keeps_ramp, case_teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
