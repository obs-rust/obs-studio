/* The lock order of a source's async_mutex and the graphics context (#7690).
 *
 * obs_enter_graphics() and obs_source_video_render() are public, so any
 * thread may draw an async source: it holds the graphics context and takes
 * async_mutex for the source's current frame (obs_source_get_frame()). The
 * graphics thread's async_tick() holds async_mutex, and when the frame has a
 * new size or format it entered the graphics context to remake the textures.
 * When both run at once, each waits for the lock of the other.
 *
 * Each case builds that meeting with public calls only. The source has an
 * async filter, which async_tick() runs with async_mutex held, before the
 * textures. At the first frame of the new size the filter waits there until
 * a second thread is inside obs_enter_graphics() and about to draw the
 * source. From then on each thread holds one lock, whatever the timing.
 *
 * If the order is right, the draw and the next ticks finish, and the drawn
 * frame is in the source's texture once: the draw thread sees it there, then
 * writes a mark over it, still inside graphics while the tick waits to make
 * the textures. The mark must stay: a tick that remakes the textures, or a
 * second upload of the frame, removes it.
 *
 * The next cases are the other side of the same window: a frame that the
 * tick brings while a draw still holds the one before. The draw is held
 * after it has taken its frame, at audio_buf_mutex, and the graphics thread
 * is held before its next tick, so that nothing else can drop or draw the
 * new frame. The next draw must show it, once, whether or not it needs new
 * textures. The frame that does has a new format, not a new size: a new size
 * would make obs_source_output_video() drop the frame before it.
 *
 * A case runs in a child process that reports
 * which thread is stuck and exits, so a deadlock is a clean failure.
 *
 * The core runs video on libobs-opengl, so the test is built on Linux only
 * and runs under xvfb-run; without a display the cases skip. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

#include "obs-internal.h"
#include <util/platform.h>
#include <util/threading.h>

#define SOURCE_ID "test_async_lock_order_source"
#define FILTER_ID "test_async_lock_order_filter"

#define OLD_SIZE 16
#define NEW_SIZE 32
#define FILL 0x5a
#define NEXT_FILL 0x3c
#define MARK 0x17

/* How long a step may take before it counts as stuck, and the whole case. */
#define STEP_TIMEOUT_MS 10000
#define CHILD_TIMEOUT_MS 90000

enum result {
	RESULT_OK,
	RESULT_SETUP_FAILED = 10,
	RESULT_NOT_TICKED,
	RESULT_DEADLOCK,
	RESULT_FRAME_LOST,
	RESULT_FRAME_REDRAWN,
};

static volatile bool gate_armed;
static volatile long frames_filtered;
static os_event_t *tick_holds_async_mutex;
static os_event_t *draw_holds_graphics;
/* The same moment, for the main thread: os_event_signal() wakes one waiter. */
static os_event_t *both_locks_held;

/* The graphics thread waits in its next tick callback, before the sources
 * tick and without a lock of the source or the graphics context. */
static volatile bool hold_next_tick;
static os_event_t *tick_held;
static os_event_t *tick_go;

static const char *test_name(void *unused)
{
	(void)unused;
	return "async lock order";
}

static void *test_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void test_destroy(void *data)
{
	(void)data;
}

/* On the graphics thread, inside async_tick(), with async_mutex held. */
static struct obs_source_frame *test_filter_video(void *data, struct obs_source_frame *frame)
{
	(void)data;
	if (frame->width == NEW_SIZE && os_atomic_exchange_bool(&gate_armed, false)) {
		os_event_signal(tick_holds_async_mutex);
		os_event_timedwait(draw_holds_graphics, STEP_TIMEOUT_MS);
	}
	os_atomic_inc_long(&frames_filtered);
	return frame;
}

static void hold_tick(void *param, float seconds)
{
	(void)param;
	(void)seconds;
	if (os_atomic_exchange_bool(&hold_next_tick, false)) {
		os_event_signal(tick_held);
		os_event_timedwait(tick_go, STEP_TIMEOUT_MS);
	}
}

static struct obs_source_info async_source = {
	.id = SOURCE_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_ASYNC_VIDEO,
	.get_name = test_name,
	.create = test_create,
	.destroy = test_destroy,
};

static struct obs_source_info async_filter = {
	.id = FILTER_ID,
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_ASYNC_VIDEO,
	.get_name = test_name,
	.create = test_create,
	.destroy = test_destroy,
	.filter_video = test_filter_video,
};

/* Inside graphics: whether the source's texture is `size` wide and high and
 * `value` in its first and last byte. */
static bool texture_is(obs_source_t *source, uint32_t size, uint8_t value)
{
	bool same = false;

	gs_texture_t *texture = source->async_textures[0];
	if (texture && gs_texture_get_width(texture) == size && gs_texture_get_height(texture) == size) {
		gs_stagesurf_t *stage = gs_stagesurface_create(size, size, gs_texture_get_color_format(texture));
		uint8_t *data;
		uint32_t linesize;
		gs_stage_texture(stage, texture);
		if (gs_stagesurface_map(stage, &data, &linesize)) {
			same = data[0] == value && data[(size - 1) * linesize + (size - 1) * 4] == value;
			gs_stagesurface_unmap(stage);
		}
		gs_stagesurface_destroy(stage);
	}
	return same;
}

/* Inside graphics: writes the mark over the source's texture. */
static void mark_texture(obs_source_t *source, uint32_t size)
{
	uint8_t pixels[NEW_SIZE * NEW_SIZE * 4];
	memset(pixels, MARK, sizeof(pixels));
	gs_texture_set_image(source->async_textures[0], pixels, size * 4, false);
}

/* Inside graphics, as a program that shows the source would. */
static void draw_source(obs_source_t *source)
{
	gs_texrender_t *target = gs_texrender_create(GS_BGRA, GS_ZS_NONE);
	if (gs_texrender_begin(target, NEW_SIZE, NEW_SIZE)) {
		gs_ortho(0.0f, NEW_SIZE, 0.0f, NEW_SIZE, -100.0f, 100.0f);
		obs_source_video_render(source);
		gs_texrender_end(target);
	}
	gs_texrender_destroy(target);
}

/* Whether another thread's async_tick() has left async_mutex. */
static bool async_mutex_is_free(obs_source_t *source, int timeout_ms)
{
	for (int i = 0; i < timeout_ms; i++) {
		if (pthread_mutex_trylock(&source->async_mutex) == 0) {
			pthread_mutex_unlock(&source->async_mutex);
			return true;
		}
		os_sleep_ms(1);
	}
	return false;
}

struct draw {
	obs_source_t *source;
	os_event_t *done;
	bool showed_frame;
};

static void *draw_thread(void *data)
{
	struct draw *draw = data;

	os_event_timedwait(tick_holds_async_mutex, STEP_TIMEOUT_MS);

	obs_enter_graphics();
	os_event_signal(draw_holds_graphics);
	os_event_signal(both_locks_held);

	/* Let the tick find out that it needs new textures and wait for
	 * graphics, so that the draw comes between the two. It still holds
	 * async_mutex if the order is wrong; the draw then waits for good. */
	if (async_mutex_is_free(draw->source, 200))
		os_sleep_ms(50);

	draw_source(draw->source);
	draw->showed_frame = texture_is(draw->source, NEW_SIZE, FILL);
	if (draw->showed_frame)
		mark_texture(draw->source, NEW_SIZE);
	obs_leave_graphics();

	os_event_signal(draw->done);
	return NULL;
}

static void output_frame(obs_source_t *source, uint32_t size, uint8_t fill, enum video_format format)
{
	static uint8_t pixels[NEW_SIZE * NEW_SIZE * 4];
	memset(pixels, fill, sizeof(pixels));

	struct obs_source_frame frame = {
		.data = {pixels},
		.linesize = {size * 4},
		.width = size,
		.height = size,
		.format = format,
		.timestamp = os_gettime_ns(),
		.full_range = true,
	};
	obs_source_output_video(source, &frame);
}

/* Lets the graphics thread filter one more frame. */
static bool wait_filtered(long count)
{
	for (int i = 0; i < STEP_TIMEOUT_MS / 5; i++) {
		if (os_atomic_load_long(&frames_filtered) >= count)
			return true;
		os_sleep_ms(5);
	}
	return false;
}

/* The next frame time: every tick that began before the call has ended. */
static bool wait_ticks(void)
{
	const uint32_t start = obs_get_total_frames();
	for (int i = 0; i < STEP_TIMEOUT_MS / 5; i++) {
		if (obs_get_total_frames() - start >= 3)
			return true;
		os_sleep_ms(5);
	}
	return false;
}

static bool init_core(void)
{
	if (!obs_startup("en-US", NULL, NULL))
		return false;

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 60,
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
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS)
		return false;

	obs_register_source(&async_source);
	obs_register_source(&async_filter);
	return true;
}

static enum result tick_and_draw(enum obs_deinterlace_mode mode)
{
	if (!init_core() || os_event_init(&tick_holds_async_mutex, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&draw_holds_graphics, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&both_locks_held, OS_EVENT_TYPE_MANUAL) != 0)
		return RESULT_SETUP_FAILED;

	obs_source_t *source = obs_source_create(SOURCE_ID, "source", NULL, NULL);
	obs_source_t *filter = obs_source_create(FILTER_ID, "filter", NULL, NULL);
	struct draw draw = {.source = source};
	if (!source || !filter || os_event_init(&draw.done, OS_EVENT_TYPE_MANUAL) != 0)
		return RESULT_SETUP_FAILED;

	/* the newest frame at each tick, whatever its timestamp */
	obs_source_set_async_unbuffered(source, true);
	obs_source_set_deinterlace_mode(source, mode);
	obs_source_filter_add(source, filter);

	/* textures of the old size */
	output_frame(source, OLD_SIZE, FILL, VIDEO_FORMAT_BGRA);
	if (!wait_filtered(1)) {
		fprintf(stderr, "the source is not ticked\n");
		return RESULT_NOT_TICKED;
	}

	pthread_t thread;
	if (pthread_create(&thread, NULL, draw_thread, &draw) != 0)
		return RESULT_SETUP_FAILED;

	os_atomic_set_bool(&gate_armed, true);
	output_frame(source, NEW_SIZE, FILL, VIDEO_FORMAT_BGRA);

	if (os_event_timedwait(both_locks_held, STEP_TIMEOUT_MS) != 0) {
		fprintf(stderr, "the frame of the new size is not ticked\n");
		return RESULT_NOT_TICKED;
	}

	const bool drawn = os_event_timedwait(draw.done, STEP_TIMEOUT_MS) == 0;
	const bool ticked = wait_ticks();
	fprintf(stderr, "draw inside obs_enter_graphics(): %s; graphics thread: %s\n", drawn ? "done" : "stuck",
		ticked ? "ticks on" : "stuck");
	if (!drawn || !ticked)
		return RESULT_DEADLOCK;
	pthread_join(thread, NULL);

	if (!draw.showed_frame) {
		fprintf(stderr, "the draw did not show the new frame\n");
		return RESULT_FRAME_LOST;
	}
	obs_enter_graphics();
	const bool kept = texture_is(source, NEW_SIZE, MARK);
	obs_leave_graphics();
	if (!kept) {
		fprintf(stderr, "the textures were remade or filled again after the draw\n");
		return RESULT_FRAME_REDRAWN;
	}

	obs_source_release(filter);
	obs_source_release(source);
	obs_shutdown();
	return RESULT_OK;
}

static void *draw_first_thread(void *data)
{
	struct draw *draw = data;

	obs_enter_graphics();
	draw_source(draw->source);
	draw->showed_frame = texture_is(draw->source, OLD_SIZE, FILL);
	obs_leave_graphics();

	os_event_signal(draw->done);
	return NULL;
}

static bool wait_frame_taken(obs_source_t *source)
{
	for (int i = 0; i < STEP_TIMEOUT_MS / 5; i++) {
		pthread_mutex_lock(&source->async_mutex);
		const bool taken = source->cur_async_frame == NULL;
		pthread_mutex_unlock(&source->async_mutex);
		if (taken)
			return true;
		os_sleep_ms(5);
	}
	return false;
}

/* A frame of `format` ticked while a draw holds the BGRA frame before. */
static enum result tick_during_draw(enum video_format format)
{
	if (!init_core() || os_event_init(&tick_held, OS_EVENT_TYPE_AUTO) != 0 ||
	    os_event_init(&tick_go, OS_EVENT_TYPE_AUTO) != 0)
		return RESULT_SETUP_FAILED;

	obs_source_t *source = obs_source_create(SOURCE_ID, "source", NULL, NULL);
	obs_source_t *filter = obs_source_create(FILTER_ID, "filter", NULL, NULL);
	struct draw draw = {.source = source};
	if (!source || !filter || os_event_init(&draw.done, OS_EVENT_TYPE_MANUAL) != 0)
		return RESULT_SETUP_FAILED;

	obs_source_set_async_unbuffered(source, true);
	obs_source_filter_add(source, filter);
	obs_add_tick_callback(hold_tick, NULL);

	/* one tick for the first frame, and the graphics thread held */
	os_atomic_set_bool(&hold_next_tick, true);
	if (os_event_timedwait(tick_held, STEP_TIMEOUT_MS) != 0)
		return RESULT_NOT_TICKED;
	output_frame(source, OLD_SIZE, FILL, VIDEO_FORMAT_BGRA);
	os_atomic_set_bool(&hold_next_tick, true);
	os_event_signal(tick_go);
	if (os_event_timedwait(tick_held, STEP_TIMEOUT_MS) != 0 || os_atomic_load_long(&frames_filtered) != 1)
		return RESULT_NOT_TICKED;

	/* waits in the queue; obs_source_output_video() takes audio_buf_mutex */
	output_frame(source, OLD_SIZE, NEXT_FILL, format);

	/* the draw takes the first frame and stops at audio_buf_mutex */
	pthread_mutex_lock(&source->audio_buf_mutex);
	pthread_t thread;
	if (pthread_create(&thread, NULL, draw_first_thread, &draw) != 0)
		return RESULT_SETUP_FAILED;
	if (!wait_frame_taken(source))
		return RESULT_NOT_TICKED;

	/* one tick for the second frame, to where it leaves async_mutex, or
	 * waits for graphics with it */
	os_atomic_set_bool(&hold_next_tick, true);
	os_event_signal(tick_go);
	if (!wait_filtered(2))
		return RESULT_NOT_TICKED;
	async_mutex_is_free(source, 200);
	pthread_mutex_unlock(&source->audio_buf_mutex);

	const bool drawn = os_event_timedwait(draw.done, STEP_TIMEOUT_MS) == 0;
	const bool ticked = os_event_timedwait(tick_held, STEP_TIMEOUT_MS) == 0;
	fprintf(stderr, "draw of the first frame: %s; graphics thread: %s\n", drawn ? "done" : "stuck",
		ticked ? "ticks on" : "stuck");
	if (!drawn || !ticked)
		return RESULT_DEADLOCK;
	pthread_join(thread, NULL);
	if (!draw.showed_frame) {
		fprintf(stderr, "the first frame was not shown\n");
		return RESULT_FRAME_LOST;
	}

	obs_enter_graphics();
	draw_source(source);
	const bool shown = texture_is(source, OLD_SIZE, NEXT_FILL);
	if (shown)
		mark_texture(source, OLD_SIZE);
	/* and nothing is left to draw a second time */
	source->async_rendered = false;
	draw_source(source);
	const bool once = shown && texture_is(source, OLD_SIZE, MARK);
	obs_leave_graphics();

	/* nor at the next ticks */
	os_event_signal(tick_go);
	if (!wait_ticks())
		return RESULT_DEADLOCK;
	obs_enter_graphics();
	draw_source(source);
	const bool still = shown && texture_is(source, OLD_SIZE, MARK);
	obs_leave_graphics();

	if (!shown) {
		fprintf(stderr, "the frame that was ticked during the draw is lost\n");
		return RESULT_FRAME_LOST;
	}
	if (!once || !still) {
		fprintf(stderr, "the frame was drawn twice\n");
		return RESULT_FRAME_REDRAWN;
	}

	obs_remove_tick_callback(hold_tick, NULL);
	obs_source_release(filter);
	obs_source_release(source);
	obs_shutdown();
	return RESULT_OK;
}

enum scenario {
	DRAW_AND_TICK,
	DRAW_AND_TICK_DEINTERLACED,
	TICK_NEW_FORMAT_DURING_DRAW,
	TICK_SAME_FORMAT_DURING_DRAW,
};

static enum result run_scenario(enum scenario scenario)
{
	switch (scenario) {
	case DRAW_AND_TICK:
		return tick_and_draw(OBS_DEINTERLACE_MODE_DISABLE);
	case DRAW_AND_TICK_DEINTERLACED:
		return tick_and_draw(OBS_DEINTERLACE_MODE_LINEAR);
	case TICK_NEW_FORMAT_DURING_DRAW:
		return tick_during_draw(VIDEO_FORMAT_BGRX);
	case TICK_SAME_FORMAT_DURING_DRAW:
		return tick_during_draw(VIDEO_FORMAT_BGRA);
	}
	return RESULT_SETUP_FAILED;
}

static void run_in_child(enum scenario scenario)
{
	const char *display = getenv("DISPLAY");
	if (!display || !*display)
		skip();

	fflush(stderr);
	const pid_t pid = fork();
	assert_true(pid >= 0);
	if (pid == 0) {
		/* not cmocka's handlers, which would run on in the child */
		signal(SIGSEGV, SIG_DFL);
		signal(SIGABRT, SIG_DFL);
		signal(SIGFPE, SIG_DFL);
		signal(SIGILL, SIG_DFL);
		signal(SIGBUS, SIG_DFL);
		const int result = (int)run_scenario(scenario);
		fflush(stderr);
		_exit(result);
	}

	int status = 0;
	pid_t ended = 0;
	for (int i = 0; i < CHILD_TIMEOUT_MS / 10 && ended == 0; i++) {
		ended = waitpid(pid, &status, WNOHANG);
		if (ended == 0)
			os_sleep_ms(10);
	}
	if (ended == 0) {
		kill(pid, SIGKILL);
		waitpid(pid, &status, 0);
		fprintf(stderr, "the case did not end within %d ms\n", CHILD_TIMEOUT_MS);
		fail();
	}
	assert_true(WIFEXITED(status));
	if (WEXITSTATUS(status) == RESULT_SETUP_FAILED)
		skip();
	assert_int_equal(WEXITSTATUS(status), RESULT_OK);
}

static void draw_and_resizing_tick_do_not_deadlock(void **state)
{
	(void)state;
	run_in_child(DRAW_AND_TICK);
}

/* The deinterlace path takes async_mutex in the draw as well
 * (deinterlace_update_async_video()), before the current frame. */
static void deinterlaced_draw_and_resizing_tick_do_not_deadlock(void **state)
{
	(void)state;
	run_in_child(DRAW_AND_TICK_DEINTERLACED);
}

static void frame_of_a_new_format_ticked_during_a_draw_is_drawn_once(void **state)
{
	(void)state;
	run_in_child(TICK_NEW_FORMAT_DURING_DRAW);
}

static void frame_of_the_same_format_ticked_during_a_draw_is_drawn_once(void **state)
{
	(void)state;
	run_in_child(TICK_SAME_FORMAT_DURING_DRAW);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(draw_and_resizing_tick_do_not_deadlock),
		cmocka_unit_test(deinterlaced_draw_and_resizing_tick_do_not_deadlock),
		cmocka_unit_test(frame_of_a_new_format_ticked_during_a_draw_is_drawn_once),
		cmocka_unit_test(frame_of_the_same_format_ticked_during_a_draw_is_drawn_once),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
