/* What Qt's QThread::wait() needs from pthread_clockjoin_np(), without Qt or
 * OBS (#7906). ci/test_sanitize_harness.py builds it with -fsanitize=thread:
 * GCC's libtsan does not know the function, so it stops this program at its
 * second thread unless tsan_clockjoin.c is linked in. The self-test also runs
 * it without TSan against glibc's own function, so both keep one contract.
 *
 * Prints the case that failed and exits with 1. */
#define _GNU_SOURCE
#include <errno.h>
#include <limits.h>
#include <pthread.h>
#include <semaphore.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

#define CHECK(condition)                                                    \
	do {                                                                \
		if (!(condition)) {                                         \
			printf("line %d failed: %s\n", __LINE__, #condition); \
			exit(1);                                            \
		}                                                           \
	} while (0)

static sem_t gate;

static void *return_argument(void *argument)
{
	return argument;
}

static void *wait_for_gate(void *argument)
{
	sem_wait(&gate);
	return argument;
}

static struct timespec after_ms(clockid_t clock, long ms)
{
	struct timespec t;
	clock_gettime(clock, &t);
	t.tv_sec += ms / 1000;
	t.tv_nsec += ms % 1000 * 1000000;
	if (t.tv_nsec >= 1000000000) {
		t.tv_nsec -= 1000000000;
		t.tv_sec++;
	}
	return t;
}

static long ms_since(const struct timespec *start)
{
	struct timespec now;
	clock_gettime(CLOCK_MONOTONIC, &now);
	return (now.tv_sec - start->tv_sec) * 1000 + (now.tv_nsec - start->tv_nsec) / 1000000;
}

static pthread_t start(void *(*run)(void *), void *argument)
{
	pthread_t thread;
	CHECK(pthread_create(&thread, NULL, run, argument) == 0);
	return thread;
}

/* glibc gives the id of a joined thread to the next one. */
static void threads_one_after_the_other(clockid_t clock)
{
	int value;
	for (int i = 0; i < 4; i++) {
		void *result = NULL;
		struct timespec deadline = after_ms(clock, 30000);
		pthread_t thread = start(return_argument, &value);
		CHECK(pthread_clockjoin_np(thread, &result, clock, &deadline) == 0);
		CHECK(result == &value);
	}
}

static void no_deadline_waits(clockid_t clock)
{
	int value;
	void *result = NULL;
	pthread_t thread = start(return_argument, &value);
	CHECK(pthread_clockjoin_np(thread, &result, clock, NULL) == 0);
	CHECK(result == &value);
}

/* A deadline that passes while the thread runs; the thread stays joinable. */
static void running_thread(clockid_t clock)
{
	int value;
	void *result = NULL;
	struct timespec begin;
	pthread_t thread = start(wait_for_gate, &value);

	clock_gettime(CLOCK_MONOTONIC, &begin);
	struct timespec deadline = after_ms(clock, 200);
	CHECK(pthread_clockjoin_np(thread, &result, clock, &deadline) == ETIMEDOUT);
	CHECK(ms_since(&begin) >= 190);
	CHECK(ms_since(&begin) < 20000);
	CHECK(result == NULL);

	/* already over */
	deadline = after_ms(clock, 0);
	CHECK(pthread_clockjoin_np(thread, &result, clock, &deadline) == ETIMEDOUT);
	deadline = (struct timespec){0, 0};
	CHECK(pthread_clockjoin_np(thread, &result, clock, &deadline) == ETIMEDOUT);

	/* not valid */
	deadline = after_ms(clock, 0);
	deadline.tv_nsec = 1000000000;
	CHECK(pthread_clockjoin_np(thread, &result, clock, &deadline) == EINVAL);
	deadline.tv_nsec = -1;
	CHECK(pthread_clockjoin_np(thread, &result, clock, &deadline) == EINVAL);

	sem_post(&gate);
	CHECK(pthread_clockjoin_np(thread, &result, clock, NULL) == 0);
	CHECK(result == &value);
}

/* A thread that has ended is joined, also when the deadline is over. */
static void ended_thread(clockid_t clock)
{
	int value;
	void *result = NULL;
	struct timespec past = {1, 0};
	pthread_t thread = start(return_argument, &value);
	int joined = ETIMEDOUT;
	for (int i = 0; i < 20000 && joined == ETIMEDOUT; i++) {
		nanosleep(&(struct timespec){0, 1000000}, NULL);
		joined = pthread_clockjoin_np(thread, &result, clock, &past);
	}
	CHECK(joined == 0);
	CHECK(result == &value);
}

static void far_deadline(clockid_t clock)
{
	struct timespec deadline = {sizeof(time_t) == 8 ? (time_t)LLONG_MAX : (time_t)INT_MAX, 999999999};
	pthread_t thread = start(return_argument, NULL);
	CHECK(pthread_clockjoin_np(thread, NULL, clock, &deadline) == 0);
}

static void other_clocks(void)
{
	struct timespec deadline = after_ms(CLOCK_REALTIME, 30000);
	pthread_t thread = start(return_argument, NULL);
	CHECK(pthread_clockjoin_np(thread, NULL, CLOCK_PROCESS_CPUTIME_ID, &deadline) == EINVAL);
	CHECK(pthread_clockjoin_np(thread, NULL, CLOCK_BOOTTIME, &deadline) == EINVAL);
	CHECK(pthread_clockjoin_np(thread, NULL, CLOCK_BOOTTIME, NULL) == EINVAL);
	CHECK(pthread_clockjoin_np(thread, NULL, CLOCK_REALTIME, &deadline) == 0);
}

int main(void)
{
	const clockid_t clocks[] = {CLOCK_MONOTONIC, CLOCK_REALTIME};
	sem_init(&gate, 0, 0);
	for (int i = 0; i < 2; i++) {
		threads_one_after_the_other(clocks[i]);
		no_deadline_waits(clocks[i]);
		running_thread(clocks[i]);
		ended_thread(clocks[i]);
		far_deadline(clocks[i]);
	}
	other_clocks();
	puts("ok");
	return 0;
}
