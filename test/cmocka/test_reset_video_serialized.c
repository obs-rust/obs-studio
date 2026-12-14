/* obs_reset_video() must not run on two threads at once (#6495).
 *
 * A reset stops and joins the graphics thread, frees the mixes and creates
 * new ones. obs-websocket runs each request on a pool thread, so two
 * SetVideoSettings requests entered the reset together: both joined the same
 * graphics thread and freed the same mixes. OBS then crashed or hung.
 *
 * second_thread_waits_for_the_reset: the first reset stops in its log line
 * "video settings reset:" (the old video is freed, the new one is not made).
 * There a second thread calls obs_reset_video() with a zero frame rate, which
 * the last gate refuses. The refusal changes nothing, so the test fails by its
 * assertion, not by a crash, when the second call gets in. The second call
 * must not return before the first reset does.
 *
 * reset_from_the_release_signal_returns: a "core_video_release" handler runs
 * inside the reset, on its thread. A call to obs_reset_video() from there must
 * return, not wait for its own caller.
 *
 * parallel_resets_leave_a_video: several threads reset with valid settings.
 * Each call must succeed, and the core must have the settings of one of them. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <string.h>
#include <errno.h>
#include <pthread.h>
#include <time.h>
#include <cmocka.h>
#include <obs.h>
#include <util/base.h>
#include <util/threading.h>

/* How long the first reset gives the second call to come back. A call that is
 * not kept out returns in microseconds. */
#define ENTRY_WINDOW_MS 500

#define THREADS 4
#define RESETS 5

static struct obs_video_info video_info(uint32_t size)
{
	struct obs_video_info ovi = {.graphics_module = GRAPHICS_MODULE_PATH,
				     .fps_num = 60,
				     .fps_den = 1,
				     .base_width = size,
				     .base_height = size,
				     .output_width = size,
				     .output_height = size,
				     .output_format = VIDEO_FORMAT_NV12,
				     .colorspace = VIDEO_CS_709,
				     .range = VIDEO_RANGE_PARTIAL,
				     .scale_type = OBS_SCALE_BICUBIC};
	return ovi;
}

struct second_call {
	pthread_mutex_t lock;
	pthread_cond_t cond;
	pthread_t thread;
	bool armed;
	bool started;
	bool calling;
	bool returned;
	bool returned_inside;
	int result;
};

static struct second_call second;
static log_handler_t previous_handler;
static void *previous_param;

static void *second_reset(void *arg)
{
	struct second_call *s = arg;
	struct obs_video_info refused = video_info(32);
	refused.fps_num = 0;

	pthread_mutex_lock(&s->lock);
	s->calling = true;
	pthread_cond_broadcast(&s->cond);
	pthread_mutex_unlock(&s->lock);

	int result = obs_reset_video(&refused);

	pthread_mutex_lock(&s->lock);
	s->result = result;
	s->returned = true;
	pthread_cond_broadcast(&s->cond);
	pthread_mutex_unlock(&s->lock);
	return NULL;
}

static void reset_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	if (second.armed && strncmp(format, "video settings reset:", 21) == 0) {
		second.armed = false;
		second.started = pthread_create(&second.thread, NULL, second_reset, &second) == 0;

		pthread_mutex_lock(&second.lock);
		while (second.started && !second.calling)
			pthread_cond_wait(&second.cond, &second.lock);

		struct timespec deadline;
		clock_gettime(CLOCK_REALTIME, &deadline);
		deadline.tv_nsec += ENTRY_WINDOW_MS * 1000000L;
		deadline.tv_sec += deadline.tv_nsec / 1000000000L;
		deadline.tv_nsec %= 1000000000L;
		while (second.started && !second.returned) {
			if (pthread_cond_timedwait(&second.cond, &second.lock, &deadline) == ETIMEDOUT)
				break;
		}
		second.returned_inside = second.returned;
		pthread_mutex_unlock(&second.lock);
	}
	if (previous_handler) {
		va_list copy;
		va_copy(copy, args);
		previous_handler(level, format, copy, previous_param);
		va_end(copy);
	}
}

static void second_thread_waits_for_the_reset(void **state)
{
	(void)state;
	struct obs_video_info first = video_info(32);
	assert_int_equal(obs_reset_video(&first), OBS_VIDEO_SUCCESS);

	memset(&second, 0, sizeof(second));
	assert_int_equal(pthread_mutex_init(&second.lock, NULL), 0);
	assert_int_equal(pthread_cond_init(&second.cond, NULL), 0);
	base_get_log_handler(&previous_handler, &previous_param);
	base_set_log_handler(reset_log_handler, NULL);
	second.armed = true;

	struct obs_video_info next = video_info(64);
	int reset = obs_reset_video(&next);

	if (second.started)
		assert_int_equal(pthread_join(second.thread, NULL), 0);
	base_set_log_handler(previous_handler, previous_param);
	pthread_cond_destroy(&second.cond);
	pthread_mutex_destroy(&second.lock);

	assert_int_equal(reset, OBS_VIDEO_SUCCESS);
	assert_true(second.started);
	assert_int_equal(second.result, OBS_VIDEO_INVALID_PARAM);
	if (second.returned_inside)
		fail_msg("obs_reset_video() ran on a second thread in the middle of a reset");
}

static int nested_result;

static void reset_in_release(void *param, calldata_t *params)
{
	(void)param;
	(void)params;
	struct obs_video_info refused = video_info(32);
	refused.fps_num = 0;
	nested_result = obs_reset_video(&refused);
}

static void reset_from_the_release_signal_returns(void **state)
{
	(void)state;
	struct obs_video_info first = video_info(32);
	assert_int_equal(obs_reset_video(&first), OBS_VIDEO_SUCCESS);

	nested_result = OBS_VIDEO_SUCCESS;
	signal_handler_connect(obs_get_signal_handler(), "core_video_release", reset_in_release, NULL);
	struct obs_video_info next = video_info(64);
	int reset = obs_reset_video(&next);
	signal_handler_disconnect(obs_get_signal_handler(), "core_video_release", reset_in_release, NULL);

	assert_int_equal(reset, OBS_VIDEO_SUCCESS);
	assert_int_equal(nested_result, OBS_VIDEO_INVALID_PARAM);
}

struct resetter {
	pthread_t thread;
	uint32_t size;
	int failed;
};

static void *reset_repeatedly(void *arg)
{
	struct resetter *r = arg;
	for (int i = 0; i < RESETS; i++) {
		struct obs_video_info ovi = video_info(r->size);
		if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS)
			r->failed++;
	}
	return NULL;
}

static void parallel_resets_leave_a_video(void **state)
{
	(void)state;
	struct obs_video_info first = video_info(32);
	assert_int_equal(obs_reset_video(&first), OBS_VIDEO_SUCCESS);

	struct resetter resetters[THREADS] = {0};
	for (int i = 0; i < THREADS; i++) {
		resetters[i].size = 64 * (uint32_t)(i + 1);
		assert_int_equal(pthread_create(&resetters[i].thread, NULL, reset_repeatedly, &resetters[i]), 0);
	}
	for (int i = 0; i < THREADS; i++)
		assert_int_equal(pthread_join(resetters[i].thread, NULL), 0);
	for (int i = 0; i < THREADS; i++)
		assert_int_equal(resetters[i].failed, 0);

	struct obs_video_info now;
	assert_true(obs_get_video_info(&now));
	assert_non_null(obs_get_video());
	assert_true(now.base_width >= 64 && now.base_width <= 64 * THREADS);
	assert_int_equal(now.base_width % 64, 0);
	assert_int_equal(now.output_width, now.base_width);
}

static int setup(void **state)
{
	(void)state;
	return obs_startup("en-US", NULL, NULL) ? 0 : -1;
}

static int teardown(void **state)
{
	(void)state;
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(second_thread_waits_for_the_reset, setup, teardown),
		cmocka_unit_test_setup_teardown(reset_from_the_release_signal_returns, setup, teardown),
		cmocka_unit_test_setup_teardown(parallel_resets_leave_a_video, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
