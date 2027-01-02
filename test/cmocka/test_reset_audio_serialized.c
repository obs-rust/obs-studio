/* obs_reset_audio2() must not run on two threads at once (#7715).
 *
 * A reset frees the core's audio (its output, mutexes, lists and monitoring
 * mix) and opens it again. Two threads that both found the audio inactive
 * freed and opened it together. Video resets have a lock since #6495.
 *
 * second_thread_waits_for_the_reset: the first reset stops in its log line
 * "audio settings reset:" (the old audio is freed, the new one is not open).
 * There a second thread calls obs_reset_audio2(NULL), which only closes the
 * audio. Nothing is open at that point, so the test fails by its assertion,
 * not by a crash, when the second call gets in. The second call must not
 * return before the first reset does.
 *
 * reset_from_the_log_handler_returns: a log handler runs inside the reset, on
 * its thread. A call to obs_reset_audio2() from there must return, not wait
 * for its own caller.
 *
 * parallel_resets_leave_an_audio: several threads reset with valid settings.
 * Each call must succeed, and the core must have the settings of one of them.
 *
 * Audio only: no video, graphics module or display is needed. */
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

static const char reset_message[] = "audio settings reset:";

static struct obs_audio_info2 audio_info(uint32_t rate)
{
	struct obs_audio_info2 info = {.samples_per_sec = rate, .speakers = SPEAKERS_STEREO};
	return info;
}

struct second_call {
	pthread_mutex_t lock;
	pthread_cond_t cond;
	pthread_t thread;
	/* Atomic, as nested_armed: any thread may log. */
	volatile bool armed;
	bool started;
	bool calling;
	bool returned;
	bool returned_inside;
	bool result;
};

static struct second_call second;
static log_handler_t previous_handler;
static void *previous_param;

static void *second_reset(void *arg)
{
	struct second_call *s = arg;

	pthread_mutex_lock(&s->lock);
	s->calling = true;
	pthread_cond_broadcast(&s->cond);
	pthread_mutex_unlock(&s->lock);

	const bool result = obs_reset_audio2(NULL);

	pthread_mutex_lock(&s->lock);
	s->result = result;
	s->returned = true;
	pthread_cond_broadcast(&s->cond);
	pthread_mutex_unlock(&s->lock);
	return NULL;
}

static void pass_on(int level, const char *format, va_list args)
{
	if (previous_handler) {
		va_list copy;
		va_copy(copy, args);
		previous_handler(level, format, copy, previous_param);
		va_end(copy);
	}
}

static void second_reset_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	if (strncmp(format, reset_message, sizeof(reset_message) - 1) == 0 &&
	    os_atomic_set_bool(&second.armed, false)) {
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
	pass_on(level, format, args);
}

static void second_thread_waits_for_the_reset(void **state)
{
	(void)state;
	struct obs_audio_info2 first = audio_info(48000);
	assert_true(obs_reset_audio2(&first));

	memset(&second, 0, sizeof(second));
	assert_int_equal(pthread_mutex_init(&second.lock, NULL), 0);
	assert_int_equal(pthread_cond_init(&second.cond, NULL), 0);
	base_get_log_handler(&previous_handler, &previous_param);
	base_set_log_handler(second_reset_log_handler, NULL);
	os_atomic_set_bool(&second.armed, true);

	struct obs_audio_info2 next = audio_info(44100);
	const bool reset = obs_reset_audio2(&next);

	if (second.started)
		assert_int_equal(pthread_join(second.thread, NULL), 0);
	base_set_log_handler(previous_handler, previous_param);
	pthread_cond_destroy(&second.cond);
	pthread_mutex_destroy(&second.lock);

	assert_true(reset);
	assert_true(second.started);
	assert_true(second.result);
	/* obs_reset_audio2() ran on a second thread in the middle of a reset. */
	assert_false(second.returned_inside);
	/* The second call came after the first, and closed its audio. */
	assert_null(obs_get_audio());
}

static volatile bool nested_armed;
static bool nested_result;

static void nested_reset_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	if (strncmp(format, reset_message, sizeof(reset_message) - 1) == 0 &&
	    os_atomic_set_bool(&nested_armed, false)) {
		nested_result = obs_reset_audio2(NULL);
	}
	pass_on(level, format, args);
}

static void reset_from_the_log_handler_returns(void **state)
{
	(void)state;
	base_get_log_handler(&previous_handler, &previous_param);
	base_set_log_handler(nested_reset_log_handler, NULL);
	os_atomic_set_bool(&nested_armed, true);
	nested_result = false;
	struct obs_audio_info2 info = audio_info(48000);
	const bool reset = obs_reset_audio2(&info);
	base_set_log_handler(previous_handler, previous_param);

	assert_true(reset);
	assert_false(os_atomic_load_bool(&nested_armed));
	assert_true(nested_result);
	assert_non_null(obs_get_audio());
}

struct resetter {
	pthread_t thread;
	uint32_t rate;
	int failed;
};

static void *reset_repeatedly(void *arg)
{
	struct resetter *r = arg;
	for (int i = 0; i < RESETS; i++) {
		struct obs_audio_info2 info = audio_info(r->rate);
		if (!obs_reset_audio2(&info))
			r->failed++;
	}
	return NULL;
}

static void parallel_resets_leave_an_audio(void **state)
{
	(void)state;
	struct resetter resetters[THREADS] = {0};
	for (int i = 0; i < THREADS; i++) {
		resetters[i].rate = 8000 * (uint32_t)(i + 1);
		assert_int_equal(pthread_create(&resetters[i].thread, NULL, reset_repeatedly, &resetters[i]), 0);
	}
	for (int i = 0; i < THREADS; i++)
		assert_int_equal(pthread_join(resetters[i].thread, NULL), 0);
	for (int i = 0; i < THREADS; i++)
		assert_int_equal(resetters[i].failed, 0);

	struct obs_audio_info now;
	assert_true(obs_get_audio_info(&now));
	assert_non_null(obs_get_audio());
	assert_true(now.samples_per_sec >= 8000 && now.samples_per_sec <= 8000 * THREADS);
	assert_int_equal(now.samples_per_sec % 8000, 0);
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
		cmocka_unit_test_setup_teardown(reset_from_the_log_handler_returns, setup, teardown),
		cmocka_unit_test_setup_teardown(parallel_resets_leave_an_audio, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
