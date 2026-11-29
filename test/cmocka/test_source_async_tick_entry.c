/* Characterize async_tick() and its steps, filter_frame() and
 * get_closest_frame() (#5929), through the real libobs (hybrid and the C
 * reference).
 *
 * obs_source_video_tick() runs async_tick() once per tick for a source with
 * OBS_SOURCE_ASYNC. Under async_mutex it asks the route
 * (obs_source_video_tick_async_route()): without deinterlacing it releases
 * cur_async_frame to the cache and takes the frame the pacing
 * (obs_source_async_pacing()) picks from the queue, dropping the frames the
 * pacing passed; with deinterlacing it runs deinterlace_process_last_frame().
 * It stores the tick's time in last_sys_timestamp, runs prev_async_frame
 * (only when deinterlacing) and then cur_async_frame through the source's
 * async filters, holding a reference on each frame during the walk and
 * dropping it from what the walk returned, and sets async_update_texture
 * from set_async_texture_size() when a current frame is left.
 *
 * The cases drive the video thread one tick at a time: a tick callback,
 * which libobs runs before it ticks the sources, sets the source's fields
 * and queues frames (step 0), and in the next tick looks at what the
 * source's tick left (step 1, and so on). The source is in no scene, so
 * nothing renders it.
 *
 * These are characterized, not endorsed. The tick needs core video, so the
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

#define SOURCE_ID "test_source_async_tick_entry_source"
#define FILTER_ID "test_source_async_tick_entry_filter"

#define CANVAS 64
#define CANVAS_FPS 30
#define W 4
#define H 4
#define SEC 1000000000ULL
#define MS 1000000ULL
/* A source clock far from 0 and from the canvas clock. */
#define T (1000ULL * SEC)
/* How long a case waits for its ticks. */
#define WAIT_LIMIT_NS (8ULL * SEC)

#define MAX_CALLS 8
#define MAX_QUEUE 8

static bool obs_up;

/* What a filter does with the frame it gets. */
enum filter_mode {
	FILTER_KEEP,
	FILTER_REPLACE,
	FILTER_DROP,
};

/* One call of the filter. */
struct call {
	struct obs_source_frame *frame;
	uint64_t ts;
	long refs;
	/* pthread_mutex_trylock() of the source's async_mutex from another
	 * thread, during the call: non-zero while the tick holds it */
	int trylock;
};

/* What the tick left, read under async_mutex. */
struct snap {
	struct obs_source_frame *cur;
	struct obs_source_frame *prev;
	size_t queued;
	uint64_t queue_ts[MAX_QUEUE];
	uint64_t last_frame_ts;
	uint64_t last_sys_timestamp;
	bool update_texture;
	size_t cache_num;
	size_t cache_used;
};

struct fixture;
typedef void (*step_fn)(struct fixture *f, int step);

struct fixture {
	obs_source_t *source;
	obs_source_t *filter;
	enum filter_mode mode;
	struct obs_source_frame *replacement;
	/* a frame outside the cache, for prev_async_frame */
	struct obs_source_frame *outside;
	/* frames the filter kept a reference to, released by the case */
	struct obs_source_frame *kept[MAX_CALLS];
	size_t num_kept;
	struct call calls[MAX_CALLS];
	size_t num_calls;

	/* the tick driver: run(f, step) on the video thread, steps times */
	step_fn run;
	int steps;
	int step;
	bool done;

	/* last_sys_timestamp when step 0 ran, and what each later step saw */
	uint64_t sys_before;
	struct snap snap[4];
	/* frames the case looks at again later */
	struct obs_source_frame *held;
	long held_refs;
	bool held_prev_frame;
	bool held_used;
	bool held_found;
};

static pthread_mutex_t drive_mutex;
static struct fixture *driven;
static struct fixture *creating;

static const char *source_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "async tick";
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
	return creating;
}

struct trylock {
	obs_source_t *source;
	int result;
};

static void *trylock_thread(void *param)
{
	struct trylock *t = param;

	t->result = pthread_mutex_trylock(&t->source->async_mutex);
	if (t->result == 0)
		pthread_mutex_unlock(&t->source->async_mutex);
	return NULL;
}

static struct obs_source_frame *filter_video(void *data, struct obs_source_frame *frame)
{
	struct fixture *f = data;
	pthread_t thread;

	if (!f || f->num_calls >= MAX_CALLS)
		return frame;
	struct call *call = &f->calls[f->num_calls++];
	struct trylock t = {.source = f->source, .result = -1};
	if (pthread_create(&thread, NULL, trylock_thread, &t) == 0)
		pthread_join(thread, NULL);
	call->trylock = t.result;
	call->frame = frame;
	call->ts = frame ? frame->timestamp : 0;
	call->refs = frame ? os_atomic_load_long(&frame->refs) : 0;

	switch (f->mode) {
	case FILTER_KEEP:
		return frame;
	case FILTER_REPLACE:
		f->kept[f->num_kept++] = frame;
		return f->replacement;
	case FILTER_DROP:
		f->kept[f->num_kept++] = frame;
		return NULL;
	}
	return frame;
}

static void tick(void *param, float seconds)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(seconds);

	pthread_mutex_lock(&drive_mutex);
	struct fixture *f = driven;
	if (f && !f->done) {
		f->run(f, f->step);
		f->step++;
		f->done = f->step >= f->steps;
	}
	pthread_mutex_unlock(&drive_mutex);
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

	pthread_mutex_init(&drive_mutex, NULL);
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

	struct obs_source_info source = {
		.id = SOURCE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_ASYNC_VIDEO,
		.get_name = source_name,
		.create = source_create,
		.destroy = source_destroy,
	};
	obs_register_source(&source);
	struct obs_source_info filter = {
		.id = FILTER_ID,
		.type = OBS_SOURCE_TYPE_FILTER,
		.output_flags = OBS_SOURCE_ASYNC_VIDEO,
		.get_name = source_name,
		.create = filter_create,
		.destroy = source_destroy,
		.filter_video = filter_video,
	};
	obs_register_source(&filter);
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
	pthread_mutex_destroy(&drive_mutex);
	return 0;
}

/* ------------------------------------------------------------------------ */

static int case_setup(void **state)
{
	if (!obs_up) {
		skip();
		return 0;
	}
	struct fixture *f = calloc(1, sizeof(*f));
	assert_non_null(f);
	f->source = obs_source_create(SOURCE_ID, "async tick source", NULL, NULL);
	assert_non_null(f->source);
	*state = f;
	return 0;
}

static void drive(struct fixture *f, step_fn run, int steps);
static void idle(struct fixture *f, int step);

/* Every case starts after the source was ticked at least once, so
 * last_sys_timestamp is the canvas time of the tick before step 0. */
static void ticked_once(struct fixture *f)
{
	drive(f, idle, 2);
}

/* Runs `run` on the video thread for `steps` ticks in a row. */
static void drive(struct fixture *f, step_fn run, int steps)
{
	pthread_mutex_lock(&drive_mutex);
	f->run = run;
	f->steps = steps;
	f->step = 0;
	f->done = false;
	driven = f;
	pthread_mutex_unlock(&drive_mutex);

	const uint64_t begin = os_gettime_ns();
	bool done = false;
	while (!done && os_gettime_ns() - begin < WAIT_LIMIT_NS) {
		os_sleep_ms(5);
		pthread_mutex_lock(&drive_mutex);
		done = f->done;
		pthread_mutex_unlock(&drive_mutex);
	}
	pthread_mutex_lock(&drive_mutex);
	driven = NULL;
	pthread_mutex_unlock(&drive_mutex);
	assert_true(done);
}

static void idle(struct fixture *f, int step)
{
	UNUSED_PARAMETER(f);
	UNUSED_PARAMETER(step);
}

static int case_teardown(void **state)
{
	struct fixture *f = *state;

	if (!f)
		return 0;
	/* the references the filter kept, as a filter gives them back */
	for (size_t i = 0; i < f->num_kept; i++)
		obs_source_release_frame(f->source, f->kept[i]);
	obs_source_output_video(f->source, NULL);
	/* the frames the source held go with the next ticks */
	drive(f, idle, 3);
	if (f->filter) {
		obs_source_filter_remove(f->source, f->filter);
		obs_source_release(f->filter);
	}
	obs_source_remove(f->source);
	obs_source_release(f->source);
	if (f->replacement)
		obs_source_frame_destroy(f->replacement);
	if (f->outside)
		obs_source_frame_destroy(f->outside);
	free(f);
	return 0;
}

static void add_filter(struct fixture *f, enum filter_mode mode)
{
	f->mode = mode;
	creating = f;
	f->filter = obs_source_create_private(FILTER_ID, "async tick filter", NULL);
	creating = NULL;
	assert_non_null(f->filter);
	obs_source_filter_add(f->source, f->filter);
}

static const uint8_t *pixels(void)
{
	static uint8_t px[W * H * 4];
	memset(px, 0x80, sizeof(px));
	return px;
}

/* Queues one frame at `ts` (cache_video() copies it into the cache). */
static void output(struct fixture *f, uint64_t ts)
{
	struct obs_source_frame frame = {
		.data = {(uint8_t *)pixels()},
		.linesize = {W * 4},
		.width = W,
		.height = H,
		.format = VIDEO_FORMAT_BGRA,
		.full_range = true,
		.timestamp = ts,
	};
	obs_source_output_video(f->source, &frame);
}

/* Step 0's fields, under async_mutex. */
static void arm(struct fixture *f, uint64_t last_frame_ts, bool unbuffered, bool update_texture)
{
	obs_source_t *s = f->source;

	pthread_mutex_lock(&s->async_mutex);
	s->last_frame_ts = last_frame_ts;
	s->async_unbuffered = unbuffered;
	s->async_update_texture = update_texture;
	f->sys_before = s->last_sys_timestamp;
	pthread_mutex_unlock(&s->async_mutex);
}

static void take_snap(struct fixture *f, struct snap *out)
{
	obs_source_t *s = f->source;

	pthread_mutex_lock(&s->async_mutex);
	out->cur = s->cur_async_frame;
	out->prev = s->prev_async_frame;
	out->queued = s->async_frames.num;
	for (size_t i = 0; i < s->async_frames.num && i < MAX_QUEUE; i++)
		out->queue_ts[i] = s->async_frames.array[i]->timestamp;
	out->last_frame_ts = s->last_frame_ts;
	out->last_sys_timestamp = s->last_sys_timestamp;
	out->update_texture = s->async_update_texture;
	out->cache_num = s->async_cache.num;
	out->cache_used = 0;
	for (size_t i = 0; i < s->async_cache.num; i++)
		if (s->async_cache.array[i].used)
			out->cache_used++;
	pthread_mutex_unlock(&s->async_mutex);
}

/* The tick ran: it stored a newer canvas time. */
static void expect_ticked(const struct fixture *f, const struct snap *s)
{
	assert_true(s->last_sys_timestamp > f->sys_before);
}

static void expect_queue(const struct snap *s, size_t num, const uint64_t *ts)
{
	assert_int_equal(s->queued, num);
	for (size_t i = 0; i < num; i++)
		assert_int_equal(s->queue_ts[i], ts[i]);
}

/* The cache entry of `frame`: whether it is in use. */
static bool cache_used(struct fixture *f, const struct obs_source_frame *frame, bool *found)
{
	obs_source_t *s = f->source;
	bool used = false;

	*found = false;
	pthread_mutex_lock(&s->async_mutex);
	for (size_t i = 0; i < s->async_cache.num; i++) {
		if (s->async_cache.array[i].frame == frame) {
			*found = true;
			used = s->async_cache.array[i].used;
		}
	}
	pthread_mutex_unlock(&s->async_mutex);
	return used;
}

/* ------------------------------------------------------------------------ */
/* the frame the pacing picks */

static void run_empty(struct fixture *f, int step)
{
	if (step == 0)
		arm(f, 1234, false, true);
	else
		take_snap(f, &f->snap[0]);
}

/* An empty queue: nothing taken, last_frame_ts untouched (the pacing is not
 * asked), and no texture size set. */
static void empty_queue_takes_nothing(void **state)
{
	struct fixture *f = *state;
	ticked_once(f);

	drive(f, run_empty, 2);
	const struct snap *s = &f->snap[0];
	expect_ticked(f, s);
	assert_null(s->cur);
	assert_null(s->prev);
	expect_queue(s, 0, NULL);
	assert_int_equal(s->last_frame_ts, 1234);
	assert_true(s->update_texture);
}

static void run_unbuffered(struct fixture *f, int step)
{
	if (step == 0) {
		arm(f, T, true, false);
		output(f, T + 1);
		output(f, T + 2);
		output(f, T + 3);
	} else {
		take_snap(f, &f->snap[0]);
	}
}

/* Unbuffered, after a frame was shown (last_frame_ts set): the newest
 * frame, the two before it dropped back to the cache; its reference count
 * is back where the queue had it. */
static void unbuffered_takes_the_newest(void **state)
{
	struct fixture *f = *state;
	ticked_once(f);

	drive(f, run_unbuffered, 2);
	const struct snap *s = &f->snap[0];
	expect_ticked(f, s);
	assert_non_null(s->cur);
	assert_int_equal(s->cur->timestamp, T + 3);
	assert_int_equal(os_atomic_load_long(&s->cur->refs), 1);
	expect_queue(s, 0, NULL);
	assert_int_equal(s->last_frame_ts, T + 3);
	assert_int_equal(s->cache_num, 3);
	assert_int_equal(s->cache_used, 1);
	assert_true(s->update_texture);
}

static void run_first(struct fixture *f, int step)
{
	if (step == 0) {
		arm(f, 0, false, false);
		output(f, T + 1);
		output(f, T + 2);
		output(f, T + 3);
	} else {
		take_snap(f, &f->snap[0]);
	}
}

/* Buffered with no frame shown yet (last_frame_ts 0): the oldest frame,
 * which seeds last_frame_ts; the others stay queued. */
static void first_frame_is_the_oldest(void **state)
{
	struct fixture *f = *state;
	ticked_once(f);

	drive(f, run_first, 2);
	const struct snap *s = &f->snap[0];
	expect_ticked(f, s);
	assert_non_null(s->cur);
	assert_int_equal(s->cur->timestamp, T + 1);
	const uint64_t rest[] = {T + 2, T + 3};
	expect_queue(s, 2, rest);
	assert_int_equal(s->last_frame_ts, T + 1);
	assert_int_equal(s->cache_used, 3);
	assert_true(s->update_texture);
}

static void run_future(struct fixture *f, int step)
{
	if (step == 0) {
		arm(f, T, false, false);
		output(f, T + SEC);
		output(f, T + SEC + 100 * MS);
	} else {
		take_snap(f, &f->snap[0]);
	}
}

/* Buffered, frames not due yet: nothing taken or dropped; the source clock
 * moves on by the canvas time since the last tick. */
static void frames_not_due_wait(void **state)
{
	struct fixture *f = *state;
	ticked_once(f);

	drive(f, run_future, 2);
	const struct snap *s = &f->snap[0];
	expect_ticked(f, s);
	assert_null(s->cur);
	const uint64_t rest[] = {T + SEC, T + SEC + 100 * MS};
	expect_queue(s, 2, rest);
	assert_int_equal(s->last_frame_ts, T + (s->last_sys_timestamp - f->sys_before));
	assert_false(s->update_texture);
}

static void run_jump(struct fixture *f, int step)
{
	if (step == 0) {
		arm(f, T, false, false);
		output(f, T + 10 * SEC);
		output(f, T + 10 * SEC + 100 * MS);
	} else {
		take_snap(f, &f->snap[0]);
	}
}

/* Buffered, a timestamp jump past MAX_TS_VAR: the front frame, which
 * becomes the clock. */
static void a_jump_takes_the_front(void **state)
{
	struct fixture *f = *state;
	ticked_once(f);

	drive(f, run_jump, 2);
	const struct snap *s = &f->snap[0];
	expect_ticked(f, s);
	assert_non_null(s->cur);
	assert_int_equal(s->cur->timestamp, T + 10 * SEC);
	const uint64_t rest[] = {T + 10 * SEC + 100 * MS};
	expect_queue(s, 1, rest);
	assert_int_equal(s->last_frame_ts, T + 10 * SEC);
	assert_true(s->update_texture);
}

static void run_passed(struct fixture *f, int step)
{
	if (step == 0) {
		arm(f, T, false, false);
		output(f, T - 100 * MS);
		output(f, T - 50 * MS);
		output(f, T + 500 * MS);
	} else {
		take_snap(f, &f->snap[0]);
	}
}

/* Buffered, the clock past two frames: the first is dropped back to the
 * cache, the second taken, the one not due stays queued. */
static void passed_frames_are_dropped(void **state)
{
	struct fixture *f = *state;
	ticked_once(f);

	drive(f, run_passed, 2);
	const struct snap *s = &f->snap[0];
	expect_ticked(f, s);
	assert_non_null(s->cur);
	assert_int_equal(s->cur->timestamp, T - 50 * MS);
	const uint64_t rest[] = {T + 500 * MS};
	expect_queue(s, 1, rest);
	assert_int_equal(s->last_frame_ts, T + (s->last_sys_timestamp - f->sys_before));
	assert_int_equal(s->cache_num, 3);
	assert_int_equal(s->cache_used, 2);
	assert_true(s->update_texture);
}

static void run_release(struct fixture *f, int step)
{
	obs_source_t *s = f->source;

	switch (step) {
	case 0:
		arm(f, 0, true, false);
		output(f, T + 1);
		break;
	case 1:
		take_snap(f, &f->snap[0]);
		pthread_mutex_lock(&s->async_mutex);
		f->held = s->cur_async_frame;
		if (f->held)
			f->held->prev_frame = true;
		pthread_mutex_unlock(&s->async_mutex);
		output(f, T + 2);
		break;
	default:
		take_snap(f, &f->snap[1]);
		f->held_used = cache_used(f, f->held, &f->held_found);
		f->held_prev_frame = f->held ? f->held->prev_frame : true;
		break;
	}
}

/* The frame held from the tick before goes back to the cache (unused, its
 * prev_frame flag cleared) before the next one is taken. */
static void held_frame_goes_back_to_the_cache(void **state)
{
	struct fixture *f = *state;
	ticked_once(f);

	drive(f, run_release, 3);
	assert_non_null(f->snap[0].cur);
	assert_int_equal(f->snap[0].cur->timestamp, T + 1);
	const struct snap *s = &f->snap[1];
	assert_non_null(s->cur);
	assert_ptr_not_equal(s->cur, f->held);
	assert_int_equal(s->cur->timestamp, T + 2);
	assert_true(f->held_found);
	assert_false(f->held_used);
	assert_false(f->held_prev_frame);
	assert_int_equal(s->cache_used, 1);
}

/* ------------------------------------------------------------------------ */
/* the filters */

static void run_one_frame(struct fixture *f, int step)
{
	if (step == 0) {
		arm(f, 0, true, false);
		output(f, T + 1);
	} else {
		take_snap(f, &f->snap[0]);
	}
}

/* The filter gets the current frame with async_mutex held and one more
 * reference on it; the reference is dropped again from what it returned. */
static void filter_gets_the_frame_under_the_lock(void **state)
{
	struct fixture *f = *state;
	ticked_once(f);

	add_filter(f, FILTER_KEEP);
	drive(f, run_one_frame, 2);
	const struct snap *s = &f->snap[0];
	assert_non_null(s->cur);
	assert_int_equal(f->num_calls, 1);
	assert_ptr_equal(f->calls[0].frame, s->cur);
	assert_int_equal(f->calls[0].ts, T + 1);
	assert_int_equal(f->calls[0].refs, 2);
	assert_int_not_equal(f->calls[0].trylock, 0);
	assert_int_equal(os_atomic_load_long(&s->cur->refs), 1);
	assert_true(s->update_texture);
}

/* A replacement becomes the current frame, and it is the one whose
 * reference is dropped: the frame passed in keeps the one taken for the
 * walk (the filter owns it now). */
static void filter_replacement_becomes_current(void **state)
{
	struct fixture *f = *state;
	ticked_once(f);

	f->replacement = obs_source_frame_create(VIDEO_FORMAT_BGRA, W, H);
	assert_non_null(f->replacement);
	f->replacement->timestamp = T + 77;
	os_atomic_set_long(&f->replacement->refs, 5);
	add_filter(f, FILTER_REPLACE);
	drive(f, run_one_frame, 2);
	const struct snap *s = &f->snap[0];
	assert_ptr_equal(s->cur, f->replacement);
	assert_int_equal(os_atomic_load_long(&f->replacement->refs), 4);
	assert_int_equal(f->num_calls, 1);
	assert_int_equal(f->calls[0].ts, T + 1);
	assert_int_equal(os_atomic_load_long(&f->calls[0].frame->refs), 2);
	assert_true(s->update_texture);
}

/* A NULL from the filter leaves no current frame: no texture size is set,
 * and the frame passed in keeps the reference taken for the walk. */
static void filter_drop_leaves_no_frame(void **state)
{
	struct fixture *f = *state;
	ticked_once(f);

	add_filter(f, FILTER_DROP);
	drive(f, run_one_frame, 2);
	const struct snap *s = &f->snap[0];
	assert_null(s->cur);
	assert_int_equal(f->num_calls, 1);
	assert_int_equal(f->calls[0].ts, T + 1);
	assert_int_equal(os_atomic_load_long(&f->calls[0].frame->refs), 2);
	assert_false(s->update_texture);
}

static void run_prev_alone(struct fixture *f, int step)
{
	obs_source_t *s = f->source;

	if (step == 0) {
		arm(f, 0, true, false);
		/* after the frame: the first frame of a new size or format
		 * frees the cache, and with it clears both slots */
		output(f, T + 1);
		pthread_mutex_lock(&s->async_mutex);
		s->prev_async_frame = f->outside;
		pthread_mutex_unlock(&s->async_mutex);
	} else {
		take_snap(f, &f->snap[0]);
		/* not the source's to release */
		pthread_mutex_lock(&s->async_mutex);
		s->prev_async_frame = NULL;
		pthread_mutex_unlock(&s->async_mutex);
	}
}

/* Without deinterlacing, prev_async_frame is neither released nor
 * filtered: only the current frame goes through the filter. */
static void without_deinterlacing_prev_is_left_alone(void **state)
{
	struct fixture *f = *state;
	ticked_once(f);

	f->outside = obs_source_frame_create(VIDEO_FORMAT_BGRA, W, H);
	assert_non_null(f->outside);
	f->outside->timestamp = T + 99;
	os_atomic_set_long(&f->outside->refs, 3);
	add_filter(f, FILTER_KEEP);
	drive(f, run_prev_alone, 2);
	const struct snap *s = &f->snap[0];
	assert_ptr_equal(s->prev, f->outside);
	assert_int_equal(os_atomic_load_long(&f->outside->refs), 3);
	assert_non_null(s->cur);
	assert_int_equal(f->num_calls, 1);
	assert_ptr_equal(f->calls[0].frame, s->cur);
}

static void run_deinterlace(struct fixture *f, int step)
{
	if (step == 0) {
		/* on the video thread, so no tick runs while it switches */
		obs_source_set_deinterlace_mode(f->source, OBS_DEINTERLACE_MODE_BLEND_2X);
		arm(f, 0, false, false);
		output(f, T + 1);
		output(f, T + 2);
	} else {
		take_snap(f, &f->snap[0]);
	}
}

/* With deinterlacing, deinterlace_process_last_frame() picks the frames,
 * and the previous frame goes through the filter before the current one. */
static void deinterlacing_filters_prev_then_cur(void **state)
{
	struct fixture *f = *state;
	ticked_once(f);

	add_filter(f, FILTER_KEEP);
	drive(f, run_deinterlace, 2);
	const struct snap *s = &f->snap[0];
	expect_ticked(f, s);
	assert_non_null(s->prev);
	assert_non_null(s->cur);
	assert_int_equal(s->prev->timestamp, T + 1);
	assert_int_equal(s->cur->timestamp, T + 2);
	expect_queue(s, 0, NULL);
	assert_int_equal(f->num_calls, 2);
	assert_ptr_equal(f->calls[0].frame, s->prev);
	assert_ptr_equal(f->calls[1].frame, s->cur);
	assert_int_not_equal(f->calls[0].trylock, 0);
	assert_int_not_equal(f->calls[1].trylock, 0);
	assert_int_equal(f->calls[0].refs, 2);
	assert_int_equal(f->calls[1].refs, 2);
	assert_int_equal(os_atomic_load_long(&s->prev->refs), 1);
	assert_int_equal(os_atomic_load_long(&s->cur->refs), 1);
	assert_true(s->update_texture);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(empty_queue_takes_nothing, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(unbuffered_takes_the_newest, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(first_frame_is_the_oldest, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(frames_not_due_wait, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(a_jump_takes_the_front, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(passed_frames_are_dropped, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(held_frame_goes_back_to_the_cache, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(filter_gets_the_frame_under_the_lock, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(filter_replacement_becomes_current, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(filter_drop_leaves_no_frame, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(without_deinterlacing_prev_is_left_alone, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(deinterlacing_filters_prev_then_cur, case_setup, case_teardown),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
