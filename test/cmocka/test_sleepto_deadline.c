/*
 * os_sleepto_ns() sleeps to an absolute deadline (#6563). The video thread
 * paces frames with it, so time the thread spends outside the sleep call
 * (signal handlers, preemption between retries) must not push the wake-up
 * past the deadline. A relative nanosleep() retried with its remainder adds
 * every interruption's handling time to the sleep; an absolute
 * clock_nanosleep() does not.
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdbool.h>
#include <string.h>
#include <signal.h>
#include <pthread.h>
#include <time.h>
#include <cmocka.h>

#include <util/platform.h>
#include <util/threading.h>

#define SLEEP_NS 100000000ULL /* 100 ms */
#define HANDLER_NS 100000ULL /* 100 us spent in each signal handler */
#define MAX_LATE_NS 10000000ULL

static volatile bool sleeping_done;

static void on_signal(int sig)
{
	(void)sig;
	/* work done outside the sleep call that a relative sleep would not count */
	struct timespec ts;
	clock_gettime(CLOCK_MONOTONIC, &ts);
	uint64_t start = (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec, now;
	do {
		clock_gettime(CLOCK_MONOTONIC, &ts);
		now = (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec;
	} while (now - start < HANDLER_NS);
}

static void *interrupter(void *arg)
{
	pthread_t target = *(pthread_t *)arg;
	while (!os_atomic_load_bool(&sleeping_done)) {
		pthread_kill(target, SIGUSR1);
		struct timespec gap = {0, 200000};
		nanosleep(&gap, NULL);
	}
	return NULL;
}

static void sleepto_keeps_deadline_under_signals(void **unused)
{
	(void)unused;
	struct sigaction sa;
	memset(&sa, 0, sizeof(sa));
	sa.sa_handler = on_signal;
	sigemptyset(&sa.sa_mask);
	sa.sa_flags = 0; /* no SA_RESTART: the sleep returns EINTR */
	assert_int_equal(sigaction(SIGUSR1, &sa, NULL), 0);

	pthread_t self = pthread_self(), thr;
	os_atomic_set_bool(&sleeping_done, false);
	assert_int_equal(pthread_create(&thr, NULL, interrupter, &self), 0);

	uint64_t deadline = os_gettime_ns() + SLEEP_NS;
	assert_true(os_sleepto_ns(deadline));
	uint64_t woke = os_gettime_ns();

	os_atomic_set_bool(&sleeping_done, true);
	pthread_join(thr, NULL);
	signal(SIGUSR1, SIG_IGN);

	assert_true(woke >= deadline);
	print_message("late by %llu ns\n", (unsigned long long)(woke - deadline));
	assert_true(woke - deadline < MAX_LATE_NS);
}

static void sleepto_past_deadline_returns_false(void **unused)
{
	(void)unused;
	uint64_t now = os_gettime_ns();
	assert_false(os_sleepto_ns(now - 1));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(sleepto_keeps_deadline_under_signals),
		cmocka_unit_test(sleepto_past_deadline_returns_false),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
