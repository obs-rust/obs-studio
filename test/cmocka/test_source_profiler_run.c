/* The source profiler's run procs (obs-rust/obs-studio#5939): a client starts
 * a run through the global proc handler, the run ends after its seconds with
 * the global source_profiler_run_finished signal, and the status and results
 * procs return its JSON, per plugin and per source.
 *
 * Core video runs with the OpenGL module at 30 fps (a limit of 33.3 ms). A
 * scene holds a quick source of this test, which signals each tick, and a
 * source of the late_source_stub module, whose video_render busy-waits for
 * 45 ms. The Settings checkbox (source_profiler_enable) stays off.
 *
 * Core video needs a graphics module, and libobs needs an X display on Linux,
 * so the cases skip without one (run under xvfb-run).
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <util/base.h>
#include <util/platform.h>
#include <util/source-profiler.h>
#include <util/threading.h>

#define TICKER_ID "test_source_profiler_run_ticker"
#define ASYNC_ID "test_source_profiler_run_async"
#define AUDIO_ID "test_source_profiler_run_audio"
#define FILTER_ID "test_source_profiler_run_audio_filter"
/* What the test filter's filter_audio busy-waits (#6015) */
#define FILTER_WAIT_NS 2000000ULL
/* What each encode call of the stub module's video encoders busy-waits
 * (late_source_stub.c, #6046) */
#define ENCODE_WAIT_NS 2000000ULL
#define VIDEO_OUTPUT_ID "test_source_profiler_run_video_output"
#define AUDIO_OUTPUT_ID "test_source_profiler_run_audio_output"
#define TIMEOUT_MS 5000
/* The settings callbacks of this test's types (#6085) busy-wait this long */
#define SETTINGS_WAIT_NS 2000000ULL
#define SETTINGS_SOURCE_ID "test_source_profiler_run_settings_source"
#define SETTINGS_VIDEO_ID "test_source_profiler_run_settings_video"
#define SETTINGS_OUTPUT_ID "test_source_profiler_run_settings_output"
#define SETTINGS_ENCODER_ID "test_source_profiler_run_settings_encoder"
/* GPU memory (#6087): the stub's GPU source keeps 64 x 64 RGBA */
#define GPU_FILTER_ID "test_source_profiler_run_gpu_filter"
#define GPU_KEPT_BYTES 16384LL
#define GPU_UPDATE_BYTES 4096LL
/* A 1 s run at 30 fps ends after 30 profiled frames; time to wait for it */
#define RUN_TIMEOUT_MS 10000

static int obs_up;
static os_event_t *tick_event;
static obs_module_t *module;
static obs_scene_t *scene;
static obs_source_t *ticker;
static obs_source_t *slow;
static obs_source_t *async_src;
static obs_source_t *audio_src;

static os_event_t *finished_event;

static void run_finished(void *data, calldata_t *cd)
{
	(void)data;
	(void)cd;
	os_event_signal(finished_event);
}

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

/* ------------------------------------------------------------------------- */
/* the ticker */

static const char *ticker_name(void *type_data)
{
	(void)type_data;
	return "run ticker";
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

/* ------------------------------------------------------------------------- */
/* an async video source that the test feeds (#5992) */

static const char *async_name(void *type_data)
{
	(void)type_data;
	return "run async";
}

/* frames a burst outputs: more than the 30 the queue holds */
#define BURST_FRAMES 45

/* A burst of BGRA frames, one millisecond apart, faster than the graphics
 * thread draws them: the queue fills and refuses the rest. */
static void output_burst(void)
{
	static uint8_t pixels[8 * 8 * 4];
	const uint64_t now = os_gettime_ns();
	for (int i = 0; i < BURST_FRAMES; i++) {
		struct obs_source_frame frame = {
			.data = {pixels},
			.linesize = {8 * 4},
			.width = 8,
			.height = 8,
			.timestamp = now + (uint64_t)i * 1000000,
			.format = VIDEO_FORMAT_BGRA,
			.full_range = true,
		};
		obs_source_output_video(async_src, &frame);
	}
}

/* ------------------------------------------------------------------------- */
/* a source with audio that the test feeds late (#5996) */

static const char *audio_name(void *type_data)
{
	(void)type_data;
	return "run audio";
}

/* Packets of silence with continuous timestamps (1024 frames, 21.3 ms
 * each), packet `n` of a stream that started at `start`. The test sends one
 * every second video frame (66.7 ms at 30 fps), so the source's audio falls
 * behind the audio thread: libobs adds buffering because of it, and drops
 * its audio once it lags further. */
static void output_audio_packet(uint64_t start, int n)
{
	static float samples[2][1024];
	struct obs_source_audio audio = {
		.data = {(const uint8_t *)samples[0], (const uint8_t *)samples[1]},
		.frames = 1024,
		.speakers = SPEAKERS_STEREO,
		.format = AUDIO_FORMAT_FLOAT_PLANAR,
		.samples_per_sec = 48000,
		.timestamp = start + (uint64_t)n * 1024 * 1000000000ULL / 48000,
	};
	obs_source_output_audio(audio_src, &audio);
}

/* ------------------------------------------------------------------------- */
/* an audio filter that takes a known time (#6015) */

static const char *filter_name(void *type_data)
{
	(void)type_data;
	return "run audio filter";
}

static struct obs_audio_data *filter_audio(void *data, struct obs_audio_data *audio)
{
	(void)data;
	const uint64_t until = os_gettime_ns() + FILTER_WAIT_NS;
	while (os_gettime_ns() < until)
		;
	return audio;
}

/* Waits for `frames` ticks that come after the call. tick_event is an auto
 * event that every tick signals, so a tick nobody waited for (one during a
 * timed run, say) leaves it set; clear that first, or the first wait returns
 * at once without a frame having passed. */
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

static obs_source_t *slow_source(void)
{
	return slow;
}

/* ------------------------------------------------------------------------- */
/* cases */

static void status_before_a_run(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	char status[512];
	call_json("source_profiler_run_status", status, sizeof(status));
	fprintf(stderr, "%s\n", status);
	assert_string_equal(status, "{\"active\":false,\"gpu\":false,\"frames\":0,\"seconds_left\":null}");
}

static void a_timed_run_ends_and_names_the_slow_plugin(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	calldata_t cd = {0};
	calldata_set_bool(&cd, "gpu", false);
	calldata_set_int(&cd, "seconds", 1);
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_start", &cd));
	assert_true(calldata_bool(&cd, "started"));
	calldata_free(&cd);

	assert_int_equal(os_event_timedwait(finished_event, RUN_TIMEOUT_MS), 0);

	char status[512];
	call_json("source_profiler_run_status", status, sizeof(status));
	fprintf(stderr, "%s\n", status);
	assert_non_null(strstr(status, "\"active\":false"));
	assert_int_equal(number_after(status, "\"frames\":"), 30);

	char results[4096];
	call_json("source_profiler_run_results", results, sizeof(results));
	fprintf(stderr, "%s\n", results);
	assert_int_equal(number_after(results, "\"frames\":"), 30);
	/* The stub's 45 ms source comes first and is late on its frames */
	const char *stub = strstr(results, "{\"plugin\":\"late_source_stub\"");
	assert_non_null(stub);
	assert_true(stub == strstr(results, "{\"plugin\":"));
	assert_true(number_after(stub, "\"render_max_ns\":") >= 45000000);
	assert_true(number_after(stub, "\"late_frames\":") >= 1);
	const char *slow = strstr(results, "{\"name\":\"run slow item\",\"plugin\":\"late_source_stub\"");
	assert_non_null(slow);
	assert_non_null(strstr(slow, "\"removed\":false"));
	assert_non_null(strstr(results, "{\"name\":\"run ticker\",\"plugin\":\"core\""));

	/* The setting is off: the profiler went off with the run. The signal
	 * comes from the collection that ends the run, before that collection
	 * turns the profiler off, so wait a frame first. */
	wait_frames(1);
	profiler_result_t r;
	assert_false(source_profiler_fill_result(slow_source(), &r));
}

static void stop_ends_an_open_run(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	calldata_t cd = {0};
	calldata_set_bool(&cd, "gpu", false);
	calldata_set_int(&cd, "seconds", 0);
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_start", &cd));
	assert_true(calldata_bool(&cd, "started"));
	calldata_free(&cd);
	wait_frames(6);
	calldata_t stop = {0};
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_stop", &stop));
	calldata_free(&stop);

	char status[512];
	call_json("source_profiler_run_status", status, sizeof(status));
	fprintf(stderr, "%s\n", status);
	assert_non_null(strstr(status, "\"active\":false"));
	assert_true(number_after(status, "\"frames\":") >= 3);
	assert_non_null(strstr(status, "\"seconds_left\":null"));
}

/* GPU self time (obs-rust/obs-studio#5957) with the real OpenGL timers: the
 * scene draws both sources inside its own pass, so its self time leaves
 * theirs out and is not over the inclusive GPU time that
 * source_profiler_fill_result() keeps for upstream. */
static void a_gpu_run_gives_each_row_gpu_self_time(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	calldata_t cd = {0};
	calldata_set_bool(&cd, "gpu", true);
	calldata_set_int(&cd, "seconds", 0);
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_start", &cd));
	assert_true(calldata_bool(&cd, "started"));
	calldata_free(&cd);
	wait_frames(20);

	profiler_result_t inclusive;
	assert_true(source_profiler_fill_result(obs_scene_get_source(scene), &inclusive));

	char results[4096];
	call_json("source_profiler_run_results", results, sizeof(results));
	fprintf(stderr, "%s\n", results);
	fprintf(stderr, "scene inclusive GPU avg %llu ns, max %llu ns\n", (unsigned long long)inclusive.render_gpu_avg,
		(unsigned long long)inclusive.render_gpu_max);

	calldata_t stop = {0};
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_stop", &stop));
	calldata_free(&stop);

	const char *names[] = {"{\"name\":\"run scene\"", "{\"name\":\"run ticker\"", "{\"name\":\"run slow item\""};
	for (size_t i = 0; i < sizeof(names) / sizeof(names[0]); i++) {
		const char *row = strstr(results, names[i]);
		assert_non_null(row);
		const char *end = strchr(row, '}');
		assert_non_null(end);
		const char *avg = strstr(row, "\"gpu_render_avg_ns\":");
		const char *max = strstr(row, "\"gpu_render_max_ns\":");
		/* Both fields, in this row */
		assert_true(avg && avg < end);
		assert_true(max && max < end);
		assert_true(number_after(row, "\"gpu_render_avg_ns\":") <= number_after(row, "\"gpu_render_max_ns\":"));
	}
	const char *scene_row = strstr(results, names[0]);
	assert_true((unsigned long long)number_after(scene_row, "\"gpu_render_max_ns\":") <=
		    (unsigned long long)inclusive.render_gpu_max);
	/* The plugin rows too */
	const char *core = strstr(results, "{\"plugin\":\"core\"");
	assert_non_null(core);
	assert_non_null(strstr(core, "\"gpu_render_avg_ns\":"));
}

/* The frame queue of an async source (obs-rust/obs-studio#5992): a burst
 * over the queue's 30 frames shows as queued and refused frames, and the
 * source's output as a frame rate. */
static void a_run_counts_the_frame_queue_of_an_async_source(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	calldata_t cd = {0};
	calldata_set_bool(&cd, "gpu", false);
	calldata_set_int(&cd, "seconds", 0);
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_start", &cd));
	assert_true(calldata_bool(&cd, "started"));
	calldata_free(&cd);
	wait_frames(3);
	output_burst();
	wait_frames(10);

	char results[8192];
	call_json("source_profiler_run_results", results, sizeof(results));
	fprintf(stderr, "%s\n", results);
	calldata_t stop = {0};
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_stop", &stop));
	calldata_free(&stop);

	const char *row = strstr(results, "{\"name\":\"run async item\"");
	assert_non_null(row);
	const char *end = strchr(row, '}');
	assert_non_null(end);
	const char *queue = strstr(row, "\"queue_max\":");
	assert_true(queue && queue < end);
	assert_true(number_after(row, "\"queue_max\":") >= 1);
	assert_true(number_after(row, "\"refused_frames\":") >= 1);
	assert_true(number_after(row, "\"input_fps_milli\":") > 0);
	/* A source without a frame queue has no queue fields */
	const char *ticker_row = strstr(results, "{\"name\":\"run ticker\"");
	assert_non_null(ticker_row);
	const char *ticker_end = strchr(ticker_row, '}');
	const char *ticker_queue = strstr(ticker_row, "\"queue_max\":");
	assert_true(!ticker_queue || ticker_queue > ticker_end);
}

/* The audio queue of a source with audio (obs-rust/obs-studio#5996): audio
 * that arrives slower than real time shows as buffering added or audio
 * dropped on that source, and a source without audio has no audio
 * fields. */
static void a_run_counts_the_audio_queue_of_a_late_source(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	calldata_t cd = {0};
	calldata_set_bool(&cd, "gpu", false);
	calldata_set_int(&cd, "seconds", 0);
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_start", &cd));
	assert_true(calldata_bool(&cd, "started"));
	calldata_free(&cd);
	wait_frames(3);
	const uint64_t start = os_gettime_ns();
	for (int i = 0; i < 30; i++) {
		output_audio_packet(start, i);
		wait_frames(2);
	}
	wait_frames(5);

	char results[8192];
	call_json("source_profiler_run_results", results, sizeof(results));
	fprintf(stderr, "%s\n", results);
	calldata_t stop = {0};
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_stop", &stop));
	calldata_free(&stop);

	const char *row = strstr(results, "{\"name\":\"run audio item\"");
	assert_non_null(row);
	const char *end = strchr(row, '}');
	assert_non_null(end);
	const char *audio = strstr(row, "\"audio_queued_max_ns\":");
	assert_true(audio && audio < end);
	/* The source's audio shows: buffered, buffering added or dropped.
	 * Which one depends on when the packets land against the audio ticks,
	 * in both libraries (traced on the check machine), so either counts. */
	assert_true(number_after(row, "\"audio_queued_max_ns\":") + number_after(row, "\"audio_buffering_added_ns\":") +
			    number_after(row, "\"audio_dropped_ns\":") >
		    0);
	const char *ticker_row = strstr(results, "{\"name\":\"run ticker\"");
	assert_non_null(ticker_row);
	const char *ticker_end = strchr(ticker_row, '}');
	const char *ticker_audio = strstr(ticker_row, "\"audio_queued_max_ns\":");
	assert_true(!ticker_audio || ticker_audio > ticker_end);
}

static void a_run_counts_the_time_in_an_audio_filter(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *filter = obs_source_create(FILTER_ID, "run audio filter", NULL, NULL);
	assert_non_null(filter);
	obs_source_filter_add(audio_src, filter);

	calldata_t cd = {0};
	calldata_set_bool(&cd, "gpu", false);
	calldata_set_int(&cd, "seconds", 0);
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_start", &cd));
	assert_true(calldata_bool(&cd, "started"));
	calldata_free(&cd);
	wait_frames(3);
	const uint64_t start = os_gettime_ns();
	for (int i = 0; i < 10; i++) {
		output_audio_packet(start, i);
		wait_frames(1);
	}
	wait_frames(5);

	char results[8192];
	call_json("source_profiler_run_results", results, sizeof(results));
	fprintf(stderr, "%s\n", results);
	calldata_t stop = {0};
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_stop", &stop));
	calldata_free(&stop);
	obs_source_filter_remove(audio_src, filter);
	obs_source_release(filter);

	/* Each packet went through the filter, which waited 2 ms each time */
	const char *row = strstr(results, "{\"name\":\"run audio filter\"");
	assert_non_null(row);
	const char *end = strchr(row, '}');
	assert_non_null(end);
	const char *calls = strstr(row, "\"audio_filter_calls\":");
	assert_true(calls && calls < end);
	assert_true(number_after(row, "\"audio_filter_calls\":") >= 1);
	assert_true(number_after(row, "\"audio_filter_max_ns\":") >= (long long)FILTER_WAIT_NS);
	assert_true(number_after(row, "\"audio_filter_ns\":") > 0);
	/* A filter has no audio queue of its own: the source's audio waits in
	 * the source's buffer (#6015) */
	const char *queue = strstr(row, "\"audio_queued_max_ns\":");
	assert_true(!queue || queue > end);
	/* A source that is not a filter has no audio filter fields */
	const char *item_row = strstr(results, "{\"name\":\"run audio item\"");
	assert_non_null(item_row);
	const char *item_end = strchr(item_row, '}');
	const char *item_filter = strstr(item_row, "\"audio_filter_ns\":");
	assert_true(!item_filter || item_filter > item_end);
}

/* ------------------------------------------------------------------------- */
/* a recording output for the stub module's encoders (#6046) */

struct run_output {
	obs_output_t *output;
	volatile bool active;
};

static const char *output_name(void *type_data)
{
	(void)type_data;
	return "run output";
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	struct run_output *out = bzalloc(sizeof(*out));
	out->output = output;
	return out;
}

static void output_destroy(void *data)
{
	bfree(data);
}

static bool output_start(void *data)
{
	struct run_output *out = data;
	if (!obs_output_can_begin_data_capture(out->output, 0) || !obs_output_initialize_encoders(out->output, 0))
		return false;
	os_atomic_set_bool(&out->active, true);
	return obs_output_begin_data_capture(out->output, 0);
}

static void output_stop(void *data, uint64_t ts)
{
	(void)ts;
	struct run_output *out = data;
	if (os_atomic_exchange_bool(&out->active, false))
		obs_output_end_data_capture(out->output);
}

static void output_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

static void output_stopped(void *data, calldata_t *cd)
{
	(void)cd;
	os_event_signal(data);
}

/* The longest wait for the encoders' rows, in frames. The audio encoder
 * starts when audio arrives, and the audio queue case before leaves up to
 * 960 ms of audio buffering. */
#define ENCODER_ROW_FRAMES 300

/* Whether `results` has an encoder row that starts with name and type */
static bool has_encoder_row(const char *results, const char *name, const char *type)
{
	char prefix[128];
	snprintf(prefix, sizeof(prefix), "{\"name\":\"%s\",\"plugin\":\"late_source_stub\",\"type\":\"%s\"", name,
		 type);
	return strstr(results, prefix) != NULL;
}

/* One output with one encoder, and the event its stop signal sets */
struct recording {
	obs_encoder_t *encoder;
	obs_output_t *output;
	os_event_t *stopped;
	bool started;
};

static void recording_start(struct recording *rec, obs_encoder_t *encoder, bool video)
{
	rec->encoder = encoder;
	assert_non_null(encoder);
	rec->output = obs_output_create(video ? VIDEO_OUTPUT_ID : AUDIO_OUTPUT_ID,
					video ? "run video output" : "run audio output", NULL, NULL);
	assert_non_null(rec->output);
	if (video) {
		obs_encoder_set_video(encoder, obs_get_video());
		obs_output_set_video_encoder(rec->output, encoder);
	} else {
		obs_encoder_set_audio(encoder, obs_get_audio());
		obs_output_set_audio_encoder(rec->output, encoder, 0);
	}
	assert_int_equal(os_event_init(&rec->stopped, OS_EVENT_TYPE_MANUAL), 0);
	signal_handler_connect(obs_output_get_signal_handler(rec->output), "stop", output_stopped, rec->stopped);
	rec->started = obs_output_start(rec->output);
	if (!rec->started)
		fprintf(stderr, "%s did not start: %s\n", obs_encoder_get_id(encoder),
			obs_output_get_last_error(rec->output));
}

static void recording_stop(struct recording *rec)
{
	if (rec->started) {
		obs_output_stop(rec->output);
		assert_int_equal(os_event_timedwait(rec->stopped, TIMEOUT_MS), 0);
	}
	signal_handler_disconnect(obs_output_get_signal_handler(rec->output), "stop", output_stopped, rec->stopped);
	obs_output_release(rec->output);
	obs_encoder_release(rec->encoder);
	os_event_destroy(rec->stopped);
}

/* Recordings with a video encoder of the stub module (`venc_id`) and, with
 * `audio`, its audio encoder inside a run, until the run has a row for each
 * (at most ENCODER_ROW_FRAMES frames); the run's results in `results`. The
 * two encoders have an output each: an output with both starts them as a
 * pair, which waits for the audio to reach the video. False when the video
 * output did not start (a texture encoder without a texture path). */
static bool record_in_a_run(const char *venc_id, bool audio, char *results, size_t size)
{
	calldata_t cd = {0};
	calldata_set_bool(&cd, "gpu", false);
	calldata_set_int(&cd, "seconds", 0);
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_start", &cd));
	assert_true(calldata_bool(&cd, "started"));
	calldata_free(&cd);

	struct recording video = {0}, sound = {0};
	recording_start(&video, obs_video_encoder_create(venc_id, "run video encoder", NULL, NULL), true);
	if (audio) {
		recording_start(&sound,
				obs_audio_encoder_create("late_stub_audio_encoder", "run audio encoder", NULL, 0, NULL),
				false);
		assert_true(sound.started);
	}
	int frames = 0;
	call_json("source_profiler_run_results", results, size);
	while (video.started && frames < ENCODER_ROW_FRAMES &&
	       !(has_encoder_row(results, "run video encoder", "video") &&
		 (!audio || has_encoder_row(results, "run audio encoder", "audio")))) {
		wait_frames(1);
		frames++;
		call_json("source_profiler_run_results", results, size);
	}
	fprintf(stderr, "after %d frames: %s\n", frames, results);
	recording_stop(&video);
	if (audio)
		recording_stop(&sound);

	calldata_t stop = {0};
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_stop", &stop));
	calldata_free(&stop);
	return video.started;
}

/* The encoder row named `name` in `results`, checked: its plugin, its type,
 * a call, and (for a video encoder) a slowest call of at least the stub's
 * wait. */
static void expect_encoder(const char *results, const char *name, const char *type, long long min_max_ns)
{
	char prefix[128];
	snprintf(prefix, sizeof(prefix), "{\"name\":\"%s\",\"plugin\":\"late_source_stub\",\"type\":\"%s\"", name,
		 type);
	const char *row = strstr(results, prefix);
	if (!row)
		fprintf(stderr, "no row %s\n", prefix);
	assert_non_null(row);
	assert_true(number_after(row, "\"encode_calls\":") >= 1);
	assert_true(number_after(row, "\"encode_max_ns\":") >= min_max_ns);
	assert_true(number_after(row, "\"encode_ns\":") > 0);
}

static void a_run_counts_the_time_in_encoders(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	char results[8192];
	assert_true(record_in_a_run("late_stub_raw_encoder", true, results, sizeof(results)));
	/* Each raw frame and each audio packet went through an encode call */
	expect_encoder(results, "run video encoder", "video", (long long)ENCODE_WAIT_NS);
	expect_encoder(results, "run audio encoder", "audio", 1);
	/* The plugin row has the encoders' time; it also has a source here */
	const char *plugin = strstr(results, "{\"plugin\":\"late_source_stub\"");
	assert_non_null(plugin);
	const char *end = strchr(plugin, '}');
	const char *calls = strstr(plugin, "\"encode_calls\":");
	assert_true(calls && calls < end);
}

static void a_run_counts_the_time_in_a_texture_encoder(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	char results[8192];
	if (!record_in_a_run("late_stub_texture_encoder", false, results, sizeof(results))) {
		/* libobs refuses a texture-only encoder without a texture path */
		skip();
	}
	expect_encoder(results, "run video encoder", "video", (long long)ENCODE_WAIT_NS);
}

/* ------------------------------------------------------------------------- */
/* the settings callbacks (obs-rust/obs-studio#6085) */

static void settings_wait(void)
{
	const uint64_t until = os_gettime_ns() + SETTINGS_WAIT_NS;
	while (os_gettime_ns() < until)
		;
}

static const char *settings_name(void *type_data)
{
	(void)type_data;
	return "run settings";
}

static void settings_update(void *data, obs_data_t *settings)
{
	(void)data;
	(void)settings;
	settings_wait();
}

/* An encoder's update returns whether it took the settings */
static bool settings_encoder_update(void *data, obs_data_t *settings)
{
	settings_update(data, settings);
	return true;
}

static obs_properties_t *settings_properties(void *data)
{
	(void)data;
	settings_wait();
	return obs_properties_create();
}

static void *settings_output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	return output;
}

static void settings_output_destroy(void *data)
{
	(void)data;
}

static bool settings_output_start(void *data)
{
	(void)data;
	return false;
}

static void settings_output_stop(void *data, uint64_t ts)
{
	(void)data;
	(void)ts;
}

static void settings_raw_video(void *data, struct video_data *frame)
{
	(void)data;
	(void)frame;
}

static void *settings_encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	return encoder;
}

static void settings_encoder_destroy(void *data)
{
	(void)data;
}

static bool settings_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	(void)data;
	(void)frame;
	(void)packet;
	*received = false;
	return true;
}

/* The settings row of `name` and `type` (kind) under core in `results` */
static const char *settings_row(const char *results, const char *name, const char *type)
{
	char prefix[160];
	snprintf(prefix, sizeof(prefix), "{\"name\":\"%s\",\"plugin\":\"core\",\"type\":\"%s\"", name, type);
	return strstr(results, prefix);
}

/* A row's calls and slowest call of one callback, checked */
static void expect_settings(const char *row, const char *callback, long long calls)
{
	char key[48];
	snprintf(key, sizeof(key), "\"%s_calls\":", callback);
	assert_int_equal(number_after(row, key), calls);
	snprintf(key, sizeof(key), "\"%s_max_ns\":", callback);
	if (calls)
		assert_true(number_after(row, key) >= (long long)SETTINGS_WAIT_NS);
	else
		assert_int_equal(number_after(row, key), 0);
}

/* Every update and get_properties call of a source, an output and an
 * encoder in a run is timed: the immediate source update, the deferred one
 * of a video source (on the video thread), the output update, the encoder
 * update a running encoder applies on its own thread, and each object's
 * get_properties. A query by type (obs_get_source_properties) has no object
 * and is not counted. */
static void a_run_counts_the_time_in_settings_callbacks(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *audio_item = obs_source_create(SETTINGS_SOURCE_ID, "settings audio item", NULL, NULL);
	obs_source_t *video_item = obs_source_create(SETTINGS_VIDEO_ID, "settings video item", NULL, NULL);
	obs_output_t *output = obs_output_create(SETTINGS_OUTPUT_ID, "settings output", NULL, NULL);
	assert_non_null(audio_item);
	assert_non_null(video_item);
	assert_non_null(output);
	wait_frames(2);

	calldata_t cd = {0};
	calldata_set_bool(&cd, "gpu", false);
	calldata_set_int(&cd, "seconds", 0);
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_start", &cd));
	assert_true(calldata_bool(&cd, "started"));
	calldata_free(&cd);

	obs_data_t *change = obs_data_create();
	obs_source_update(audio_item, change);
	obs_properties_destroy(obs_source_properties(audio_item));
	obs_properties_destroy(obs_get_source_properties(SETTINGS_SOURCE_ID));
	obs_source_update(video_item, change);
	obs_output_update(output, change);
	obs_properties_destroy(obs_output_properties(output));

	struct recording rec = {0};
	recording_start(&rec, obs_video_encoder_create(SETTINGS_ENCODER_ID, "settings encoder", NULL, NULL), true);
	assert_true(rec.started);
	obs_encoder_update(rec.encoder, change);
	obs_properties_destroy(obs_encoder_properties(rec.encoder));
	obs_data_release(change);

	/* The deferred source update and the encoder update come on later
	 * frames */
	char results[16384];
	int frames = 0;
	call_json("source_profiler_run_results", results, sizeof(results));
	while (frames < ENCODER_ROW_FRAMES) {
		const char *video_row = settings_row(results, "settings video item", "source");
		const char *encoder_row = settings_row(results, "settings encoder", "encoder");
		if (video_row && number_after(video_row, "\"update_calls\":") == 1 && encoder_row &&
		    number_after(encoder_row, "\"update_calls\":") == 1)
			break;
		wait_frames(1);
		frames++;
		call_json("source_profiler_run_results", results, sizeof(results));
	}
	fprintf(stderr, "after %d frames: %s\n", frames, results);
	recording_stop(&rec);
	calldata_t stop = {0};
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_stop", &stop));
	calldata_free(&stop);

	const char *row = settings_row(results, "settings audio item", "source");
	assert_non_null(row);
	expect_settings(row, "update", 1);
	expect_settings(row, "properties", 1);
	row = settings_row(results, "settings video item", "source");
	assert_non_null(row);
	expect_settings(row, "update", 1);
	expect_settings(row, "properties", 0);
	row = settings_row(results, "settings output", "output");
	assert_non_null(row);
	expect_settings(row, "update", 1);
	expect_settings(row, "properties", 1);
	row = settings_row(results, "settings encoder", "encoder");
	assert_non_null(row);
	expect_settings(row, "update", 1);
	expect_settings(row, "properties", 1);

	/* The core plugin row has the sums */
	const char *plugin = strstr(results, "{\"plugin\":\"core\"");
	assert_non_null(plugin);
	assert_true(number_after(plugin, "\"update_calls\":") >= 4);
	assert_true(number_after(plugin, "\"properties_calls\":") >= 3);

	obs_output_release(output);
	obs_source_release(video_item);
	obs_source_release(audio_item);
	obs_wait_for_destroy_queue();
}

/* ------------------------------------------------------------------------- */
/* GPU memory (obs-rust/obs-studio#6087) */

static const char *gpu_filter_name(void *type_data)
{
	(void)type_data;
	return "run gpu filter";
}

/* Renders its target through the filter's own texture (no direct
 * rendering), which libobs makes in this callback, so it is the filter's */
static void gpu_filter_render(void *data, gs_effect_t *effect)
{
	obs_source_t *filter = data;
	(void)effect;
	if (obs_source_process_filter_begin(filter, GS_RGBA, OBS_NO_DIRECT_RENDERING))
		obs_source_process_filter_end(filter, obs_get_base_effect(OBS_EFFECT_DEFAULT), 64, 64);
}

/* The source `name` of `plugin` in the run's GPU memory list */
static const char *gpu_row(const char *results, const char *name, const char *plugin)
{
	const char *list = strstr(results, "\"gpu_memory\":[");
	char prefix[160];
	snprintf(prefix, sizeof(prefix), "{\"name\":\"%s\",\"plugin\":\"%s\"", name, plugin);
	return list ? strstr(list, prefix) : NULL;
}

/* GPU resources made through libobs are counted for the source whose
 * callback made them: the stub's GPU source keeps a texture from create,
 * makes one in its (deferred) update that its next render frees, and makes
 * and frees one in each render; the filter on it renders through libobs'
 * filter texture. A source destroyed with its texture alive keeps it as not
 * freed, its row marked removed. The destroys run on the destruction
 * thread, not where the textures were made. */
static void a_run_counts_gpu_memory_per_source(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *keep = obs_source_create("late_stub_gpu", "run gpu keep", NULL, NULL);
	obs_source_t *filter = obs_source_create_private(GPU_FILTER_ID, "run gpu filter", NULL);
	assert_non_null(keep);
	assert_non_null(filter);
	obs_source_filter_add(keep, filter);
	obs_sceneitem_t *keep_item = obs_scene_add(scene, keep);
	assert_non_null(keep_item);
	wait_frames(2);

	calldata_t cd = {0};
	calldata_set_bool(&cd, "gpu", false);
	calldata_set_int(&cd, "seconds", 0);
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_start", &cd));
	assert_true(calldata_bool(&cd, "started"));
	calldata_free(&cd);

	obs_data_t *change = obs_data_create();
	obs_source_update(keep, change);
	obs_data_release(change);
	obs_data_t *leaky = obs_data_create();
	obs_data_set_bool(leaky, "leak", true);
	obs_source_t *leak = obs_source_create("late_stub_gpu", "run gpu leak", leaky, NULL);
	obs_data_release(leaky);
	assert_non_null(leak);
	obs_sceneitem_t *leak_item = obs_scene_add(scene, leak);
	assert_non_null(leak_item);
	wait_frames(3);
	obs_sceneitem_remove(leak_item);
	obs_source_release(leak);
	obs_wait_for_destroy_queue();
	wait_frames(1);

	char results[32768];
	call_json("source_profiler_run_results", results, sizeof(results));
	fprintf(stderr, "%s\n", results);
	calldata_t stop = {0};
	assert_true(proc_handler_call(obs_get_proc_handler(), "source_profiler_run_stop", &stop));
	calldata_free(&stop);

	/* Kept: one texture live; the update's and the renders' are freed */
	const char *row = gpu_row(results, "run gpu keep", "late_source_stub");
	assert_non_null(row);
	assert_int_equal(number_after(row, "\"bytes\":"), GPU_KEPT_BYTES);
	assert_int_equal(number_after(row, "\"resources\":"), 1);
	assert_true(number_after(row, "\"peak_bytes\":") >= GPU_KEPT_BYTES + GPU_UPDATE_BYTES);
	assert_true(number_after(row, "\"destroys\":") >= 2);
	assert_int_equal(number_after(row, "\"creates\":"), number_after(row, "\"destroys\":"));
	assert_non_null(strstr(row, "\"removed\":false}"));

	/* Leaked: destroyed with its texture alive */
	row = gpu_row(results, "run gpu leak", "late_source_stub");
	assert_non_null(row);
	assert_int_equal(number_after(row, "\"bytes\":"), GPU_KEPT_BYTES);
	assert_int_equal(number_after(row, "\"resources\":"), 1);
	assert_int_equal(number_after(row, "\"creates\":") - number_after(row, "\"destroys\":"), 1);
	assert_non_null(strstr(row, "\"removed\":true}"));

	/* The filter's texture, made in its render: 64 x 64 RGBA */
	row = gpu_row(results, "run gpu filter", "core");
	assert_non_null(row);
	assert_true(number_after(row, "\"bytes\":") >= GPU_KEPT_BYTES);
	assert_true(number_after(row, "\"resources\":") >= 1);

	/* The plugin row has the sum of its sources */
	const char *plugin = strstr(results, "{\"plugin\":\"late_source_stub\"");
	assert_non_null(plugin);
	assert_int_equal(number_after(plugin, "\"gpu_mem_bytes\":"), 2 * GPU_KEPT_BYTES);
	assert_int_equal(number_after(plugin, "\"gpu_mem_resources\":"), 2);

	calldata_t freed = {0};
	assert_true(proc_handler_call(obs_get_proc_handler(), "late_stub_gpu_free_leaked", &freed));
	assert_int_equal(calldata_int(&freed, "freed"), 1);
	calldata_free(&freed);
	obs_sceneitem_remove(keep_item);
	obs_source_filter_remove(keep, filter);
	obs_source_release(filter);
	obs_source_release(keep);
	obs_wait_for_destroy_queue();
}

/* ------------------------------------------------------------------------- */

static int group_setup(void **state)
{
	(void)state;
	if (os_event_init(&tick_event, OS_EVENT_TYPE_AUTO) != 0 ||
	    os_event_init(&finished_event, OS_EVENT_TYPE_AUTO) != 0)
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

	struct obs_source_info async_info = {
		.id = ASYNC_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_ASYNC_VIDEO,
		.get_name = async_name,
		.create = ticker_create,
		.destroy = ticker_destroy,
	};
	obs_register_source(&async_info);

	struct obs_source_info audio_info = {
		.id = AUDIO_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_AUDIO,
		.get_name = audio_name,
		.create = ticker_create,
		.destroy = ticker_destroy,
	};
	obs_register_source(&audio_info);

	struct obs_source_info filter_info = {
		.id = FILTER_ID,
		.type = OBS_SOURCE_TYPE_FILTER,
		.output_flags = OBS_SOURCE_AUDIO,
		.get_name = filter_name,
		.create = ticker_create,
		.destroy = ticker_destroy,
		.filter_audio = filter_audio,
	};
	obs_register_source(&filter_info);

	struct obs_output_info output_info = {
		.id = VIDEO_OUTPUT_ID,
		.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED,
		.get_name = output_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
	};
	obs_register_output(&output_info);
	output_info.id = AUDIO_OUTPUT_ID;
	output_info.flags = OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED;
	obs_register_output(&output_info);

	struct obs_source_info gpu_filter_info = {
		.id = GPU_FILTER_ID,
		.type = OBS_SOURCE_TYPE_FILTER,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = gpu_filter_name,
		.create = ticker_create,
		.destroy = ticker_destroy,
		.video_render = gpu_filter_render,
	};
	obs_register_source(&gpu_filter_info);

	struct obs_source_info settings_info = {
		.id = SETTINGS_SOURCE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_AUDIO,
		.get_name = settings_name,
		.create = ticker_create,
		.destroy = ticker_destroy,
		.update = settings_update,
		.get_properties = settings_properties,
	};
	obs_register_source(&settings_info);
	/* A video source defers its update to the video thread */
	settings_info.id = SETTINGS_VIDEO_ID;
	settings_info.output_flags = OBS_SOURCE_VIDEO;
	settings_info.get_width = ticker_size;
	settings_info.get_height = ticker_size;
	settings_info.video_render = ticker_render;
	obs_register_source(&settings_info);

	struct obs_output_info settings_output = {
		.id = SETTINGS_OUTPUT_ID,
		.flags = OBS_OUTPUT_VIDEO,
		.get_name = settings_name,
		.create = settings_output_create,
		.destroy = settings_output_destroy,
		.start = settings_output_start,
		.stop = settings_output_stop,
		.raw_video = settings_raw_video,
		.update = settings_update,
		.get_properties = settings_properties,
	};
	obs_register_output(&settings_output);

	struct obs_encoder_info settings_encoder = {
		.id = SETTINGS_ENCODER_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = settings_name,
		.create = settings_encoder_create,
		.destroy = settings_encoder_destroy,
		.encode = settings_encode,
		.update = settings_encoder_update,
		.get_properties = settings_properties,
	};
	obs_register_encoder(&settings_encoder);

	signal_handler_connect(obs_get_signal_handler(), "source_profiler_run_finished", run_finished, NULL);

	ticker = obs_source_create(TICKER_ID, "run ticker", NULL, NULL);
	slow = obs_source_create("late_stub_slow", "run slow item", NULL, NULL);
	async_src = obs_source_create(ASYNC_ID, "run async item", NULL, NULL);
	audio_src = obs_source_create(AUDIO_ID, "run audio item", NULL, NULL);
	scene = obs_scene_create("run scene");
	if (!ticker || !slow || !async_src || !audio_src || !scene)
		return -1;
	obs_scene_add(scene, ticker);
	obs_scene_add(scene, slow);
	obs_scene_add(scene, async_src);
	obs_scene_add(scene, audio_src);
	obs_set_output_source(0, obs_scene_get_source(scene));
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		signal_handler_disconnect(obs_get_signal_handler(), "source_profiler_run_finished", run_finished, NULL);
		obs_set_output_source(0, NULL);
		obs_scene_release(scene);
		obs_wait_for_destroy_queue();
		obs_source_release(audio_src);
		obs_source_release(async_src);
		obs_source_release(slow);
		obs_source_release(ticker);
		obs_wait_for_destroy_queue();
		obs_shutdown();
	}
	os_event_destroy(tick_event);
	os_event_destroy(finished_event);
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(status_before_a_run),
		cmocka_unit_test(a_timed_run_ends_and_names_the_slow_plugin),
		cmocka_unit_test(stop_ends_an_open_run),
		cmocka_unit_test(a_gpu_run_gives_each_row_gpu_self_time),
		cmocka_unit_test(a_run_counts_the_frame_queue_of_an_async_source),
		cmocka_unit_test(a_run_counts_the_audio_queue_of_a_late_source),
		cmocka_unit_test(a_run_counts_the_time_in_an_audio_filter),
		cmocka_unit_test(a_run_counts_the_time_in_encoders),
		cmocka_unit_test(a_run_counts_the_time_in_a_texture_encoder),
		cmocka_unit_test(a_run_counts_the_time_in_settings_callbacks),
		cmocka_unit_test(a_run_counts_gpu_memory_per_source),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
