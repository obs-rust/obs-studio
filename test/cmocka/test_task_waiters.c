/* Several threads in os_task_queue_wait() on one queue (#8479).
 *
 * They shared one auto-reset event. When the queue's thread handled two wait
 * markers before either waiting thread woke, the event was signalled twice but
 * set once: one thread returned, and the other waited forever.
 *
 * every_wait_returns: threads that only wait, again and again. All of them
 * must finish. A lost thread cannot be joined, so the test counts the finished
 * waits, with a time limit, and then leaves the queue behind.
 *
 * waits_return_while_tasks_run: the same while another thread queues tasks.
 * Every task must run too. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <pthread.h>
#include <cmocka.h>
#include <util/platform.h>
#include <util/task.h>
#include <util/threading.h>

#define WAITERS 4
#define WAITS 2000
#define TASKS 2000
/* All waits take milliseconds. */
#define LIMIT_MS 20000

struct queue_use {
	os_task_queue_t *queue;
	volatile long waits;
	volatile long tasks;
};

/* Not on a stack: a lost thread keeps using it. */
static struct queue_use uses[2];

static void *wait_repeatedly(void *param)
{
	struct queue_use *use = param;
	for (int i = 0; i < WAITS; i++) {
		os_task_queue_wait(use->queue);
		os_atomic_inc_long(&use->waits);
	}
	return NULL;
}

static void count_task(void *param)
{
	struct queue_use *use = param;
	os_atomic_inc_long(&use->tasks);
}

static void wait_from_all_threads(struct queue_use *use, int tasks)
{
	use->queue = os_task_queue_create();
	assert_non_null(use->queue);

	pthread_t threads[WAITERS];
	for (int i = 0; i < WAITERS; i++)
		assert_int_equal(pthread_create(&threads[i], NULL, wait_repeatedly, use), 0);
	for (int i = 0; i < tasks; i++)
		assert_true(os_task_queue_queue_task(use->queue, count_task, use));

	for (int ms = 0; ms < LIMIT_MS && os_atomic_load_long(&use->waits) < WAITERS * WAITS; ms++)
		os_sleep_ms(1);
	const long waits = os_atomic_load_long(&use->waits);
	if (waits < WAITERS * WAITS)
		fprintf(stderr, "%ld of %d waits returned\n", waits, WAITERS * WAITS);
	assert_int_equal(waits, WAITERS * WAITS);

	for (int i = 0; i < WAITERS; i++)
		assert_int_equal(pthread_join(threads[i], NULL), 0);
	os_task_queue_destroy(use->queue);
	assert_int_equal(os_atomic_load_long(&use->tasks), tasks);
}

static void every_wait_returns(void **state)
{
	(void)state;
	wait_from_all_threads(&uses[0], 0);
}

static void waits_return_while_tasks_run(void **state)
{
	(void)state;
	wait_from_all_threads(&uses[1], TASKS);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(every_wait_returns),
		cmocka_unit_test(waits_return_while_tasks_run),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
