/* Regression test for #7896: audio buffering that grows by one tick on every
 * tick, up to the 960 ms maximum, because one source started a few
 * microseconds before a tick.
 *
 * When a source's audio starts before the tick, the audio thread adds as many
 * ticks of buffering as the difference needs. The difference is rounded down
 * to samples first, so the last fraction of a sample adds nothing and the
 * source is still that much before the tick. The original then treats it as
 * behind: its audio is neither mixed nor discarded, so on the next tick it is
 * a whole tick behind, one more tick is added, and so on.
 *
 * Each case starts a core, and a raw audio callback, which runs on the audio
 * thread between two ticks, sends one long packet whose timestamp is a chosen
 * distance from the start of the next tick. So the case does not depend on
 * timing. It reads the added buffering from the log, and the level of the
 * program mix. Only the public API is used.
 *
 * libobs-c-reference keeps the original's behaviour (an intentional
 * difference, in rust/README.md). The same cases show it there.
 *
 * Mixing a source needs core video, so the test only builds on Linux and runs
 * under xvfb-run; without a display the cases skip.
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <util/base.h>
#include <util/bmem.h>
#include <util/platform.h>
#include <util/threading.h>

#define RATE 48000
#define TICK_NS 21333333ULL
#define LEVEL 0.5f
#define SOURCE_ID "test_sub_sample_start"
#define PACKET_FRAMES (AUDIO_OUTPUT_FRAMES * 120)
/* Program audio to see after the source has started. */
#define TICKS_AFTER 12
#define MAX_BUFFERING_MS 960

static bool c_reference;

struct probe {
	obs_source_t *source;
	uint64_t early_ns;
	float *samples;
	/* The start of the tick the packet was sent for, 0 before that. */
	uint64_t next_tick;
	/* Average level of that tick, in per cent of the packet's. */
	long first_level;
	long last_level;
	os_event_t *done;
};

/* Written by the audio thread through the log handler. */
static volatile long buffering_lines;
static volatile long buffering_total_ms;

static void log_handler(int level, const char *format, va_list args, void *param)
{
	char line[1024];
	int added, total;

	(void)level;
	(void)param;
	vsnprintf(line, sizeof(line), format, args);
	if (sscanf(line, "adding %d milliseconds of audio buffering, total audio buffering is now %d", &added,
		   &total) == 2) {
		os_atomic_inc_long(&buffering_lines);
		os_atomic_set_long(&buffering_total_ms, total);
	}
}

static const char *source_name(void *unused)
{
	(void)unused;
	return "sub-sample start";
}

static void *source_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void source_destroy(void *data)
{
	(void)data;
}

static void raw_audio(void *param, size_t mix_idx, struct audio_data *data)
{
	struct probe *p = param;
	(void)mix_idx;

	if (!p->next_tick) {
		p->next_tick = data->timestamp + TICK_NS;
		struct obs_source_audio packet = {
			.data = {(uint8_t *)p->samples, (uint8_t *)p->samples},
			.frames = PACKET_FRAMES,
			.speakers = SPEAKERS_STEREO,
			.format = AUDIO_FORMAT_FLOAT_PLANAR,
			.samples_per_sec = RATE,
			.timestamp = p->next_tick - p->early_ns,
		};
		obs_source_output_audio(p->source, &packet);
		return;
	}

	double sum = 0.0;
	const float *samples = (const float *)data->data[0];
	for (uint32_t i = 0; i < data->frames; i++)
		sum += fabsf(samples[i]);
	p->last_level = lround(sum * 100.0 / data->frames / LEVEL);
	/* The tick grid is rounded to ns. */
	if (data->timestamp < p->next_tick + TICK_NS / 2)
		p->first_level = p->last_level;
	if (data->timestamp >= p->next_tick + TICKS_AFTER * TICK_NS)
		os_event_signal(p->done);
}

/* A core of its own for each case: the buffering stays until audio is reset. */
static bool start_core(void)
{
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return false;
	}
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	struct obs_audio_info oai = {.samples_per_sec = RATE, .speakers = SPEAKERS_STEREO};
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS || !obs_reset_audio(&oai)) {
		fprintf(stderr, "skipped: no core video or audio\n");
		obs_shutdown();
		return false;
	}
	struct obs_source_info info = {
		.id = SOURCE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_AUDIO,
		.get_name = source_name,
		.create = source_create,
		.destroy = source_destroy,
	};
	obs_register_source(&info);
	return true;
}

/* Starts a source @early_ns before a tick. The hybrid must end with
 * @want_ms of buffering and have the source in the mix from that tick on. */
static void run_case(uint64_t early_ns, long want_ms, bool c_grows)
{
	if (!start_core())
		skip();

	struct probe p = {.early_ns = early_ns, .first_level = -1};
	p.samples = bmalloc(PACKET_FRAMES * sizeof(float));
	for (size_t i = 0; i < PACKET_FRAMES; i++)
		p.samples[i] = LEVEL;
	assert_int_equal(os_event_init(&p.done, OS_EVENT_TYPE_MANUAL), 0);
	os_atomic_set_long(&buffering_lines, 0);
	os_atomic_set_long(&buffering_total_ms, 0);

	p.source = obs_source_create_private(SOURCE_ID, "early", NULL);
	assert_non_null(p.source);
	obs_set_output_source(0, p.source);
	obs_add_raw_audio_callback(0, NULL, raw_audio, &p);
	int timed_out = os_event_timedwait(p.done, 20000);
	obs_remove_raw_audio_callback(0, raw_audio, &p);

	obs_set_output_source(0, NULL);
	obs_source_release(p.source);
	obs_shutdown();
	os_event_destroy(p.done);
	bfree(p.samples);

	long lines = os_atomic_load_long(&buffering_lines);
	long total = os_atomic_load_long(&buffering_total_ms);
	fprintf(stderr, "%llu ns early: %ld buffering lines, %ld ms in total, level %ld%% at first, %ld%% at last\n",
		(unsigned long long)early_ns, lines, total, p.first_level, p.last_level);

	assert_int_equal(timed_out, 0);
	assert_int_equal(p.last_level, 100);
	if (c_reference && c_grows) {
		assert_int_equal(total, MAX_BUFFERING_MS);
		return;
	}
	assert_int_equal(total, want_ms);
	assert_int_equal(p.first_level, 100);
}

/* Controls: the same in both libraries. */
static void on_the_tick(void **state)
{
	(void)state;
	run_case(0, 0, false);
}

static void half_a_tick_early(void **state)
{
	(void)state;
	run_case(TICK_NS / 2, 21, false);
}

/* #7896 */
static void ten_microseconds_early(void **state)
{
	(void)state;
	run_case(10000, 0, true);
}

/* The one tick that is added leaves the source 10 us before it. */
static void a_tick_and_ten_microseconds_early(void **state)
{
	(void)state;
	run_case(TICK_NS + 10000, 21, true);
}

static int group_setup(void **state)
{
	(void)state;
	const char *path = getenv("LD_LIBRARY_PATH");
	c_reference = path && strstr(path, "libobs-c-reference");
	base_set_log_handler(log_handler, NULL);
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(on_the_tick),
		cmocka_unit_test(half_a_tick_early),
		cmocka_unit_test(ten_microseconds_early),
		cmocka_unit_test(a_tick_and_ten_microseconds_early),
	};
	return cmocka_run_group_tests(tests, group_setup, NULL);
}
