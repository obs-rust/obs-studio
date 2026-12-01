/* Tier 2: the time in outputs in a source profiler run (obs-rust/obs-studio#6057),
 * against libobs and libobs-c-reference.
 *
 * The outputs of the late_source_stub module busy-wait in each data call and
 * count their calls (the proc late_stub_output_calls). A run while each one
 * records must give the output a row under the module's plugin, with a slowest
 * call of at least the wait, and as many calls as the output counted: a data
 * call site that the profiler does not time shows as a shortfall. The three
 * cases reach the three kinds of call site: raw_video and raw_audio of a raw
 * output, encoded_packet through the interleaving of a video and an audio
 * encoder, and encoded_packet without it (video only).
 *
 * The cases are in their own process, away from test_source_profiler_run's
 * audio queue case: a run of that case leaves the audio at the maximum
 * buffering, and an output with a video and an audio encoder starts them as a
 * pair, which waits for the audio to reach the video. */
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <util/base.h>
#include <util/platform.h>
#include <util/threading.h>

#define TICKER_ID "test_source_profiler_outputs_ticker"
/* What each data call of the stub outputs busy-waits (late_source_stub.c) */
#define OUTPUT_WAIT_NS 500000LL
#define TIMEOUT_MS 5000
/* The longest wait for an output's row, in frames, and the frames a case
 * records at least */
#define ROW_FRAMES 300
#define MIN_FRAMES 30
/* The profiler's calls may miss a call in flight at a stop, no more */
#define CALLS_SLACK 2

static int obs_up;
static os_event_t *tick_event;
static obs_module_t *module;
static obs_scene_t *scene;
static obs_source_t *ticker;

/* A proc of the global handler that returns a JSON string, copied. */
static void call_json(const char *proc, char *out, size_t size)
{
	calldata_t cd = {0};
	assert_true(proc_handler_call(obs_get_proc_handler(), proc, &cd));
	const char *json = calldata_string(&cd, "json");
	snprintf(out, size, "%s", json ? json : "");
	calldata_free(&cd);
}

/* The number after `key` in `text`, or -1. */
static long long number_after(const char *text, const char *key)
{
	const char *at = strstr(text, key);
	return at ? strtoll(at + strlen(key), NULL, 10) : -1;
}

/* The stub outputs' own call counts */
struct calls {
	long long raw_video;
	long long raw_audio;
	long long encoded;
};

static struct calls stub_calls(void)
{
	calldata_t cd = {0};
	assert_true(proc_handler_call(obs_get_proc_handler(), "late_stub_output_calls", &cd));
	struct calls calls = {
		.raw_video = calldata_int(&cd, "raw_video"),
		.raw_audio = calldata_int(&cd, "raw_audio"),
		.encoded = calldata_int(&cd, "encoded"),
	};
	calldata_free(&cd);
	return calls;
}

/* ------------------------------------------------------------------------- */
/* the ticker: a source, so the run has profiled frames */

static const char *ticker_name(void *type_data)
{
	(void)type_data;
	return "outputs ticker";
}

static void *ticker_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void ticker_destroy(void *data)
{
	(void)data;
}

static uint32_t ticker_size(void *data)
{
	(void)data;
	return 8;
}

static void ticker_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
}

static void ticker_tick(void *data, float seconds)
{
	(void)data;
	(void)seconds;
	os_event_signal(tick_event);
}

/* Waits for `frames` ticks that come after the call (#6043). */
static void wait_frames(int frames)
{
	os_event_reset(tick_event);
	for (int i = 0; i < frames; i++) {
		if (os_event_timedwait(tick_event, TIMEOUT_MS) != 0) {
			fprintf(stderr, "no video tick within %d ms\n", TIMEOUT_MS);
			fail();
		}
	}
}

/* ------------------------------------------------------------------------- */

static void output_stopped(void *data, calldata_t *cd)
{
	(void)cd;
	os_event_signal(data);
}

/* The output row named `name` in `results`, or NULL. */
static const char *output_row(const char *results, const char *name, const char *type)
{
	char prefix[160];
	snprintf(prefix, sizeof(prefix), "{\"name\":\"%s\",\"plugin\":\"late_source_stub\",\"type\":\"%s\"", name,
		 type);
	return strstr(results, prefix);
}

/* One recording inside a run: the output `output_id` named `name`, with the
 * stub module's raw video encoder (`video_encoder`) and audio encoder
 * (`audio_encoder`) where asked. The output is created two frames before it
 * starts, so the profiler's first read of it is its start, and read two
 * frames after it stopped, so its last calls are in. Returns the stub's calls
 * while it recorded and leaves the run's results in `results`. */
static struct calls record_in_a_run(const char *output_id, const char *name, const char *type, bool video_encoder,
				    bool audio_encoder, char *results, size_t size)
{
	calldata_t cd = {0};
	calldata_set_bool(&cd, "gpu", false);
	calldata_set_int(&cd, "seconds", 0);
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_start", &cd));
	assert_true(calldata_bool(&cd, "started"));
	calldata_free(&cd);

	obs_output_t *output = obs_output_create(output_id, name, NULL, NULL);
	assert_non_null(output);
	obs_encoder_t *venc = NULL;
	obs_encoder_t *aenc = NULL;
	if (video_encoder) {
		venc = obs_video_encoder_create("late_stub_raw_encoder", "outputs video encoder", NULL, NULL);
		assert_non_null(venc);
		obs_encoder_set_video(venc, obs_get_video());
		obs_output_set_video_encoder(output, venc);
	}
	if (audio_encoder) {
		aenc = obs_audio_encoder_create("late_stub_audio_encoder", "outputs audio encoder", NULL, 0, NULL);
		assert_non_null(aenc);
		obs_encoder_set_audio(aenc, obs_get_audio());
		obs_output_set_audio_encoder(output, aenc, 0);
	}
	os_event_t *stopped;
	assert_int_equal(os_event_init(&stopped, OS_EVENT_TYPE_MANUAL), 0);
	signal_handler_connect(obs_output_get_signal_handler(output), "stop", output_stopped, stopped);
	wait_frames(2);

	const struct calls before = stub_calls();
	if (!obs_output_start(output))
		fprintf(stderr, "%s did not start: %s\n", output_id, obs_output_get_last_error(output));
	assert_true(obs_output_active(output));
	int frames = 0;
	call_json("source_profiler_run_results", results, size);
	while (frames < ROW_FRAMES && (frames < MIN_FRAMES || !output_row(results, name, type))) {
		wait_frames(1);
		frames++;
		call_json("source_profiler_run_results", results, size);
	}
	obs_output_stop(output);
	assert_int_equal(os_event_timedwait(stopped, TIMEOUT_MS), 0);
	wait_frames(2);
	const struct calls after = stub_calls();
	call_json("source_profiler_run_results", results, size);
	fprintf(stderr, "%s after %d frames: %s\n", output_id, frames, results);

	calldata_t stop = {0};
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_stop", &stop));
	calldata_free(&stop);
	signal_handler_disconnect(obs_output_get_signal_handler(output), "stop", output_stopped, stopped);
	obs_output_release(output);
	obs_encoder_release(aenc);
	obs_encoder_release(venc);
	os_event_destroy(stopped);

	const struct calls during = {
		.raw_video = after.raw_video - before.raw_video,
		.raw_audio = after.raw_audio - before.raw_audio,
		.encoded = after.encoded - before.encoded,
	};
	return during;
}

/* The row of `name`: a slowest call of at least the stub's wait, time, and
 * the calls the stub counted, less at most CALLS_SLACK. */
static void expect_output(const char *results, const char *name, const char *type, long long stub)
{
	const char *row = output_row(results, name, type);
	if (!row)
		fprintf(stderr, "no %s row for %s; the output counted %lld calls\n", type, name, stub);
	assert_non_null(row);
	const long long calls = number_after(row, "\"output_calls\":");
	fprintf(stderr, "%s: profiler %lld calls, the output %lld\n", name, calls, stub);
	assert_true(stub >= 1);
	assert_true(calls <= stub && calls >= stub - CALLS_SLACK);
	assert_true(number_after(row, "\"output_max_ns\":") >= OUTPUT_WAIT_NS);
	assert_true(number_after(row, "\"output_ns\":") > 0);
}

static void a_run_counts_the_raw_calls_of_a_raw_output(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	char results[8192];
	const struct calls stub = record_in_a_run("late_stub_raw_output", "outputs raw output", "raw", false, false,
						  results, sizeof(results));
	expect_output(results, "outputs raw output", "raw", stub.raw_video + stub.raw_audio);
	assert_true(stub.raw_video >= 1 && stub.raw_audio >= 1);
	/* The plugin row has the output time */
	const char *plugin = strstr(results, "{\"plugin\":\"late_source_stub\"");
	assert_non_null(plugin);
	const char *end = strchr(plugin, '}');
	const char *calls = strstr(plugin, "\"output_calls\":");
	assert_true(calls && calls < end);
}

static void a_run_counts_the_interleaved_packets_of_an_encoded_output(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	char results[8192];
	const struct calls stub = record_in_a_run("late_stub_encoded_output", "outputs encoded output", "encoded", true,
						  true, results, sizeof(results));
	expect_output(results, "outputs encoded output", "encoded", stub.encoded);
}

static void a_run_counts_the_packets_of_a_video_only_encoded_output(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	char results[8192];
	const struct calls stub = record_in_a_run("late_stub_encoded_video_output", "outputs video output", "encoded",
						  true, false, results, sizeof(results));
	expect_output(results, "outputs video output", "encoded", stub.encoded);
}

/* ------------------------------------------------------------------------- */

static int group_setup(void **state)
{
	(void)state;
	if (os_event_init(&tick_event, OS_EVENT_TYPE_AUTO) != 0)
		return -1;

	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up)
		return 0;
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai))
		return -1;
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
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		obs_up = 0;
		return 0;
	}

	if (obs_open_module(&module, LATE_STUB_PATH, "") != MODULE_SUCCESS || !obs_init_module(module))
		return -1;

	struct obs_source_info info = {
		.id = TICKER_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = ticker_name,
		.create = ticker_create,
		.destroy = ticker_destroy,
		.get_width = ticker_size,
		.get_height = ticker_size,
		.video_render = ticker_render,
		.video_tick = ticker_tick,
	};
	obs_register_source(&info);

	ticker = obs_source_create(TICKER_ID, "outputs ticker", NULL, NULL);
	scene = obs_scene_create("outputs scene");
	if (!ticker || !scene)
		return -1;
	obs_scene_add(scene, ticker);
	obs_set_output_source(0, obs_scene_get_source(scene));
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_set_output_source(0, NULL);
		obs_scene_release(scene);
		obs_wait_for_destroy_queue();
		obs_source_release(ticker);
		obs_wait_for_destroy_queue();
		obs_shutdown();
	}
	os_event_destroy(tick_event);
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(a_run_counts_the_raw_calls_of_a_raw_output),
		cmocka_unit_test(a_run_counts_the_interleaved_packets_of_an_encoded_output),
		cmocka_unit_test(a_run_counts_the_packets_of_a_video_only_encoded_output),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
