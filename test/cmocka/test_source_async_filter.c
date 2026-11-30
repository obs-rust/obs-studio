/* Characterize filter_async_video() and filter_async_audio() (#5917), which
 * run an async source's frame and audio packet through its filters, through
 * the real libobs (hybrid and the C reference).
 *
 * Both walk the filters from the last in the array to the first, so the
 * filter added first runs first (obs_source_filter_add() inserts at 0). A
 * disabled filter is skipped, and so is one without data (its create
 * callback failed) or without the callback. Each filter gets what the one
 * before returned; a NULL stops the walk. filter_async_video() holds
 * filter_mutex for the walk; filter_async_audio() takes no lock, because
 * obs_source_output_audio() holds it around the call. Each callback checks
 * from another thread that filter_mutex is held.
 *
 * The video walk runs on the video thread, in async_tick(). The source is
 * unbuffered, so the next tick takes the frame, and it has one frame in
 * each case, so each walk runs once. The cases wait for a few ticks after
 * the frame. The audio walk runs in obs_source_output_audio(), on the test
 * thread; a capture callback sees what the walk returned.
 *
 * These are characterized, not endorsed. Video needs core video, so the
 * cases run (under xvfb-run) on Linux and skip without a display. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs-internal.h>
#include <util/platform.h>
#include <util/threading.h>

#define SOURCE_ID "test_source_async_filter_source"
#define FILTER_ID "test_source_async_filter_filter"
#define BARE_ID "test_source_async_filter_bare"
#define NO_DATA_ID "test_source_async_filter_no_data"

#define CANVAS 64
#define CANVAS_FPS 30
#define RATE 48000
#define FRAMES 256
#define W 4
#define H 4
/* How long a case waits for the ticks after its frame. */
#define WAIT_LIMIT_NS (4ULL * 1000000000ULL)

static bool obs_up;

/* What a filter does when it is called, and what it saw. */
struct rule {
	char name;
	bool drop;
	struct obs_source_frame *replace_frame;
	struct obs_audio_data *replace_audio;
	obs_source_t *parent;
	int count;
	void *seen;
	/* pthread_mutex_trylock() of the parent's filter_mutex from another
	 * thread, during the call: non-zero while the walk holds it */
	int trylock;
};

static struct rule *next_rule;
static pthread_mutex_t order_mutex;
static char order[16];
static size_t order_len;
/* calls of a filter whose create callback failed */
static volatile long no_data_calls;
static volatile long ticks;

static const char *source_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "async filter";
}

static void source_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static void *source_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	return source;
}

static void *filter_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	UNUSED_PARAMETER(source);
	return next_rule;
}

static void *no_data_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	UNUSED_PARAMETER(source);
	return NULL;
}

static void *trylock_thread(void *param)
{
	struct rule *rule = param;

	rule->trylock = pthread_mutex_trylock(&rule->parent->filter_mutex);
	if (rule->trylock == 0)
		pthread_mutex_unlock(&rule->parent->filter_mutex);
	return NULL;
}

static void record(struct rule *rule, void *in)
{
	pthread_t thread;

	rule->count++;
	rule->seen = in;
	rule->trylock = -1;
	if (pthread_create(&thread, NULL, trylock_thread, rule) == 0)
		pthread_join(thread, NULL);
	pthread_mutex_lock(&order_mutex);
	if (order_len < sizeof(order) - 1)
		order[order_len++] = rule->name;
	pthread_mutex_unlock(&order_mutex);
}

static struct obs_source_frame *filter_video(void *data, struct obs_source_frame *frame)
{
	struct rule *rule = data;

	record(rule, frame);
	if (!rule->drop && !rule->replace_frame)
		return frame;
	/* A filter that keeps the frame (NULL) or returns another one owns
	 * the frame it was given and hands it back, as the async delay
	 * filter does. Otherwise its cached copy leaks (#5984). */
	obs_source_release_frame(rule->parent, frame);
	return rule->drop ? NULL : rule->replace_frame;
}

static struct obs_audio_data *filter_audio(void *data, struct obs_audio_data *audio)
{
	struct rule *rule = data;

	record(rule, audio);
	if (rule->drop)
		return NULL;
	return rule->replace_audio ? rule->replace_audio : audio;
}

static struct obs_source_frame *no_data_video(void *data, struct obs_source_frame *frame)
{
	UNUSED_PARAMETER(data);
	os_atomic_inc_long(&no_data_calls);
	return frame;
}

static struct obs_audio_data *no_data_audio(void *data, struct obs_audio_data *audio)
{
	UNUSED_PARAMETER(data);
	os_atomic_inc_long(&no_data_calls);
	return audio;
}

static void tick(void *param, float seconds)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(seconds);
	os_atomic_inc_long(&ticks);
}

static void quiet_log(int level, const char *format, va_list args, void *param)
{
	UNUSED_PARAMETER(level);
	UNUSED_PARAMETER(format);
	UNUSED_PARAMETER(args);
	UNUSED_PARAMETER(param);
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);

	pthread_mutex_init(&order_mutex, NULL);
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = CANVAS_FPS,
		.fps_den = 1,
		.base_width = CANVAS,
		.base_height = CANVAS,
		.output_width = CANVAS,
		.output_height = CANVAS,
		.output_format = VIDEO_FORMAT_BGRA,
		.colorspace = VIDEO_CS_SRGB,
		.range = VIDEO_RANGE_FULL,
		.scale_type = OBS_SCALE_POINT,
	};
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		return 0;
	}
	struct obs_audio_info oai = {.samples_per_sec = RATE, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "obs_reset_audio failed\n");
		obs_shutdown();
		return -1;
	}

	struct obs_source_info source = {
		.id = SOURCE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_ASYNC_VIDEO | OBS_SOURCE_AUDIO,
		.get_name = source_name,
		.create = source_create,
		.destroy = source_destroy,
	};
	obs_register_source(&source);
	struct obs_source_info filter = {
		.id = FILTER_ID,
		.type = OBS_SOURCE_TYPE_FILTER,
		.output_flags = OBS_SOURCE_ASYNC_VIDEO | OBS_SOURCE_AUDIO,
		.get_name = source_name,
		.create = filter_create,
		.destroy = source_destroy,
		.filter_video = filter_video,
		.filter_audio = filter_audio,
	};
	obs_register_source(&filter);
	/* a filter with neither callback */
	struct obs_source_info bare = {
		.id = BARE_ID,
		.type = OBS_SOURCE_TYPE_FILTER,
		.output_flags = OBS_SOURCE_ASYNC_VIDEO | OBS_SOURCE_AUDIO,
		.get_name = source_name,
		.create = filter_create,
		.destroy = source_destroy,
	};
	obs_register_source(&bare);
	/* a filter whose create callback fails, so its data is NULL */
	struct obs_source_info no_data = {
		.id = NO_DATA_ID,
		.type = OBS_SOURCE_TYPE_FILTER,
		.output_flags = OBS_SOURCE_ASYNC_VIDEO | OBS_SOURCE_AUDIO,
		.get_name = source_name,
		.create = no_data_create,
		.destroy = source_destroy,
		.filter_video = no_data_video,
		.filter_audio = no_data_audio,
	};
	obs_register_source(&no_data);
	obs_add_tick_callback(tick, NULL);
	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (obs_up) {
		obs_remove_tick_callback(tick, NULL);
		obs_shutdown();
	}
	pthread_mutex_destroy(&order_mutex);
	return 0;
}

/* ------------------------------------------------------------------------ */

#define MAX_FILTERS 6

struct fixture {
	obs_source_t *source;
	obs_source_t *filters[MAX_FILTERS];
	size_t num_filters;
	struct rule rules[MAX_FILTERS];
	struct obs_source_frame *replacement;
	/* what the capture callback saw */
	int captured;
	uint32_t captured_frames;
	uint64_t captured_ts;
	float captured_first;
};

static void capture(void *param, obs_source_t *source, const struct audio_data *data, bool muted)
{
	struct fixture *f = param;

	UNUSED_PARAMETER(source);
	UNUSED_PARAMETER(muted);
	f->captured++;
	f->captured_frames = data->frames;
	f->captured_ts = data->timestamp;
	f->captured_first = data->frames ? ((const float *)data->data[0])[0] : 0.0f;
}

static int case_setup(void **state)
{
	if (!obs_up) {
		skip();
		return 0;
	}
	struct fixture *f = calloc(1, sizeof(*f));
	assert_non_null(f);
	f->source = obs_source_create(SOURCE_ID, "async filter source", NULL, NULL);
	assert_non_null(f->source);
	obs_source_set_async_unbuffered(f->source, true);
	obs_source_add_audio_capture_callback(f->source, capture, f);
	pthread_mutex_lock(&order_mutex);
	order_len = 0;
	memset(order, 0, sizeof(order));
	pthread_mutex_unlock(&order_mutex);
	os_atomic_set_long(&no_data_calls, 0);
	*state = f;
	return 0;
}

static void wait_ticks(long n)
{
	const long start = os_atomic_load_long(&ticks);
	const uint64_t begin = os_gettime_ns();
	while (os_atomic_load_long(&ticks) - start < n && os_gettime_ns() - begin < WAIT_LIMIT_NS)
		os_sleep_ms(5);
	assert_true(os_atomic_load_long(&ticks) - start >= n);
}

static int case_teardown(void **state)
{
	struct fixture *f = *state;

	if (!f)
		return 0;
	obs_source_output_video(f->source, NULL);
	/* the frame the source held goes with the next tick */
	wait_ticks(3);
	obs_source_remove_audio_capture_callback(f->source, capture, f);
	for (size_t i = 0; i < f->num_filters; i++) {
		obs_source_filter_remove(f->source, f->filters[i]);
		obs_source_release(f->filters[i]);
	}
	obs_source_remove(f->source);
	obs_source_release(f->source);
	if (f->replacement)
		obs_source_frame_destroy(f->replacement);
	free(f);
	return 0;
}

/* Adds a filter of `id` named `name`, first in the walk's order after the
 * ones added before. */
static struct rule *add(struct fixture *f, const char *id, char name)
{
	assert_true(f->num_filters < MAX_FILTERS);
	struct rule *rule = &f->rules[f->num_filters];
	rule->name = name;
	rule->parent = f->source;
	next_rule = rule;
	char filter_name[2] = {name, 0};
	obs_source_t *filter = obs_source_create_private(id, filter_name, NULL);
	assert_non_null(filter);
	obs_source_filter_add(f->source, filter);
	f->filters[f->num_filters++] = filter;
	return rule;
}

static struct rule *add_filter(struct fixture *f, char name)
{
	return add(f, FILTER_ID, name);
}

static void expect_order(const char *want)
{
	pthread_mutex_lock(&order_mutex);
	char got[sizeof(order)];
	memcpy(got, order, sizeof(order));
	pthread_mutex_unlock(&order_mutex);
	assert_string_equal(got, want);
}

/* The rule was called once, with filter_mutex held, and saw `in`. */
static void expect_called(const struct rule *rule, const void *in)
{
	assert_int_equal(rule->count, 1);
	assert_ptr_equal(rule->seen, in);
	assert_int_not_equal(rule->trylock, 0);
}

static const uint8_t *pixels(void)
{
	static uint8_t px[W * H * 4];
	memset(px, 0x80, sizeof(px));
	return px;
}

/* One frame, then the ticks that take it and walk the filters. */
static void send_frame(struct fixture *f)
{
	struct obs_source_frame frame = {
		.data = {(uint8_t *)pixels()},
		.linesize = {W * 4},
		.width = W,
		.height = H,
		.format = VIDEO_FORMAT_BGRA,
		.full_range = true,
		.timestamp = os_gettime_ns(),
	};
	obs_source_output_video(f->source, &frame);
	wait_ticks(4);
}

static float left[FRAMES];
static float right[FRAMES];

static void send_audio(struct fixture *f, float value)
{
	for (size_t i = 0; i < FRAMES; i++) {
		left[i] = value;
		right[i] = -value;
	}
	struct obs_source_audio audio = {
		.data = {(const uint8_t *)left, (const uint8_t *)right},
		.frames = FRAMES,
		.speakers = SPEAKERS_STEREO,
		.format = AUDIO_FORMAT_FLOAT_PLANAR,
		.samples_per_sec = RATE,
		.timestamp = os_gettime_ns(),
	};
	obs_source_output_audio(f->source, &audio);
}

/* ------------------------------------------------------------------------ */
/* video */

/* No filter: nothing is called (the frame goes on). */
static void video_without_filters(void **state)
{
	struct fixture *f = *state;

	send_frame(f);
	expect_order("");
}

/* The filter added first runs first, each with filter_mutex held, and each
 * gets the frame the one before returned: the source's cached frame. */
static void video_runs_the_chain_in_order(void **state)
{
	struct fixture *f = *state;

	struct rule *a = add_filter(f, 'A');
	struct rule *b = add_filter(f, 'B');
	struct rule *c = add_filter(f, 'C');
	send_frame(f);
	expect_order("ABC");
	assert_non_null(a->seen);
	expect_called(a, a->seen);
	expect_called(b, a->seen);
	expect_called(c, a->seen);
}

/* A disabled filter is skipped; the next one gets the frame. */
static void video_skips_a_disabled_filter(void **state)
{
	struct fixture *f = *state;

	struct rule *a = add_filter(f, 'A');
	struct rule *b = add_filter(f, 'B');
	struct rule *c = add_filter(f, 'C');
	obs_source_set_enabled(f->filters[1], false);
	send_frame(f);
	expect_order("AC");
	assert_int_equal(b->count, 0);
	expect_called(c, a->seen);
}

/* Every filter disabled: none is called. */
static void video_with_every_filter_disabled(void **state)
{
	struct fixture *f = *state;

	add_filter(f, 'A');
	add_filter(f, 'B');
	obs_source_set_enabled(f->filters[0], false);
	obs_source_set_enabled(f->filters[1], false);
	send_frame(f);
	expect_order("");
}

/* A filter without data, and one without the callback, are skipped. */
static void video_skips_a_filter_without_data_or_callback(void **state)
{
	struct fixture *f = *state;

	struct rule *a = add_filter(f, 'A');
	struct rule *bare = add(f, BARE_ID, 'x');
	add(f, NO_DATA_ID, 'y');
	struct rule *d = add_filter(f, 'D');
	send_frame(f);
	expect_order("AD");
	assert_int_equal(bare->count, 0);
	assert_int_equal(os_atomic_load_long(&no_data_calls), 0);
	expect_called(d, a->seen);
}

/* A NULL stops the walk: the filters after it are not called. */
static void video_stops_at_null(void **state)
{
	struct fixture *f = *state;

	add_filter(f, 'A');
	struct rule *b = add_filter(f, 'B');
	struct rule *c = add_filter(f, 'C');
	b->drop = true;
	send_frame(f);
	expect_order("AB");
	assert_int_equal(c->count, 0);
}

/* A NULL from the first filter: nothing else is called. */
static void video_stops_at_null_from_the_first(void **state)
{
	struct fixture *f = *state;

	struct rule *a = add_filter(f, 'A');
	struct rule *b = add_filter(f, 'B');
	a->drop = true;
	send_frame(f);
	expect_order("A");
	assert_int_equal(b->count, 0);
}

/* A NULL from the last filter: every filter was called. */
static void video_null_from_the_last(void **state)
{
	struct fixture *f = *state;

	struct rule *a = add_filter(f, 'A');
	struct rule *b = add_filter(f, 'B');
	b->drop = true;
	send_frame(f);
	expect_order("AB");
	expect_called(b, a->seen);
}

/* The next filter gets the frame a filter returns instead. */
static void video_passes_a_replacement_on(void **state)
{
	struct fixture *f = *state;

	f->replacement = obs_source_frame_create(VIDEO_FORMAT_BGRA, W, H);
	assert_non_null(f->replacement);
	struct rule *a = add_filter(f, 'A');
	struct rule *b = add_filter(f, 'B');
	struct rule *c = add_filter(f, 'C');
	a->replace_frame = f->replacement;
	send_frame(f);
	expect_order("ABC");
	assert_ptr_not_equal(a->seen, f->replacement);
	expect_called(b, f->replacement);
	expect_called(c, f->replacement);
}

/* ------------------------------------------------------------------------ */
/* audio */

/* No filter: the packet goes on. */
static void audio_without_filters(void **state)
{
	struct fixture *f = *state;

	send_audio(f, 0.25f);
	expect_order("");
	assert_int_equal(f->captured, 1);
	assert_int_equal(f->captured_frames, FRAMES);
	assert_true(f->captured_first == 0.25f);
}

/* The filter added first runs first, with filter_mutex held (by
 * obs_source_output_audio()), each with the source's audio_data. */
static void audio_runs_the_chain_in_order(void **state)
{
	struct fixture *f = *state;

	struct rule *a = add_filter(f, 'A');
	struct rule *b = add_filter(f, 'B');
	struct rule *c = add_filter(f, 'C');
	send_audio(f, 0.5f);
	expect_order("ABC");
	expect_called(a, &f->source->audio_data);
	expect_called(b, &f->source->audio_data);
	expect_called(c, &f->source->audio_data);
	assert_int_equal(f->captured, 1);
	assert_int_equal(f->captured_frames, FRAMES);
	assert_true(f->captured_first == 0.5f);
}

/* A disabled filter is skipped. */
static void audio_skips_a_disabled_filter(void **state)
{
	struct fixture *f = *state;

	add_filter(f, 'A');
	struct rule *b = add_filter(f, 'B');
	struct rule *c = add_filter(f, 'C');
	obs_source_set_enabled(f->filters[1], false);
	send_audio(f, 0.5f);
	expect_order("AC");
	assert_int_equal(b->count, 0);
	expect_called(c, &f->source->audio_data);
	assert_int_equal(f->captured, 1);
}

/* A filter without data, and one without the callback, are skipped. */
static void audio_skips_a_filter_without_data_or_callback(void **state)
{
	struct fixture *f = *state;

	add_filter(f, 'A');
	add(f, NO_DATA_ID, 'y');
	struct rule *bare = add(f, BARE_ID, 'x');
	struct rule *d = add_filter(f, 'D');
	send_audio(f, 0.5f);
	expect_order("AD");
	assert_int_equal(bare->count, 0);
	assert_int_equal(os_atomic_load_long(&no_data_calls), 0);
	expect_called(d, &f->source->audio_data);
	assert_int_equal(f->captured, 1);
}

/* A NULL stops the walk, and nothing goes on. */
static void audio_stops_at_null(void **state)
{
	struct fixture *f = *state;

	add_filter(f, 'A');
	struct rule *b = add_filter(f, 'B');
	struct rule *c = add_filter(f, 'C');
	b->drop = true;
	send_audio(f, 0.5f);
	expect_order("AB");
	assert_int_equal(c->count, 0);
	assert_int_equal(f->captured, 0);
}

/* A NULL from the last filter: every filter was called, nothing goes on. */
static void audio_null_from_the_last(void **state)
{
	struct fixture *f = *state;

	add_filter(f, 'A');
	struct rule *b = add_filter(f, 'B');
	b->drop = true;
	send_audio(f, 0.5f);
	expect_order("AB");
	expect_called(b, &f->source->audio_data);
	assert_int_equal(f->captured, 0);
}

static float replacement_left[8] = {0.75f, 0.75f, 0.75f, 0.75f, 0.75f, 0.75f, 0.75f, 0.75f};
static float replacement_right[8];

/* The next filter gets the packet a filter returns instead, and it is what
 * goes on. */
static void audio_passes_a_replacement_on(void **state)
{
	struct fixture *f = *state;

	struct obs_audio_data replaced = {
		.data = {(uint8_t *)replacement_left, (uint8_t *)replacement_right},
		.frames = 8,
		.timestamp = os_gettime_ns(),
	};
	struct rule *a = add_filter(f, 'A');
	struct rule *b = add_filter(f, 'B');
	struct rule *c = add_filter(f, 'C');
	b->replace_audio = &replaced;
	send_audio(f, 0.5f);
	expect_order("ABC");
	expect_called(a, &f->source->audio_data);
	expect_called(b, &f->source->audio_data);
	expect_called(c, &replaced);
	assert_int_equal(f->captured, 1);
	assert_int_equal(f->captured_frames, 8);
	assert_true(f->captured_first == 0.75f);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(video_without_filters, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(video_runs_the_chain_in_order, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(video_skips_a_disabled_filter, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(video_with_every_filter_disabled, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(video_skips_a_filter_without_data_or_callback, case_setup,
						case_teardown),
		cmocka_unit_test_setup_teardown(video_stops_at_null, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(video_stops_at_null_from_the_first, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(video_null_from_the_last, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(video_passes_a_replacement_on, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(audio_without_filters, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(audio_runs_the_chain_in_order, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(audio_skips_a_disabled_filter, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(audio_skips_a_filter_without_data_or_callback, case_setup,
						case_teardown),
		cmocka_unit_test_setup_teardown(audio_stops_at_null, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(audio_null_from_the_last, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(audio_passes_a_replacement_on, case_setup, case_teardown),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
