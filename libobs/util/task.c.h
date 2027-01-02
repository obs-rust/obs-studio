#include "build/libobs-util.pch.h"

struct os_task_queue {
	pthread_t thread;
	os_sem_t *sem;
	long id;

	/* How many entries that are not wait markers the thread has taken. */
	uint64_t tasks_begun;
	/* A wait marker was reached; each waiting thread checks its own. */
	pthread_cond_t wait_cond;

	pthread_mutex_t mutex;
	struct deque tasks;
};

/* One os_task_queue_wait(), on its stack: several threads may wait at once.
 * Guarded by the queue's mutex. */
struct os_task_wait {
	struct os_task_queue *tq;
	uint64_t begun_before;
	bool tasks_processed;
	bool done;
};

struct os_task_info {
	os_task_t task;
	void *param;
};

static THREAD_LOCAL bool exit_thread = false;
static THREAD_LOCAL long thread_id = 0;
static volatile long thread_id_counter = 1;

static void *tiny_tubular_task_thread(void *param);

os_task_queue_t *os_task_queue_create(void)
{
	struct os_task_queue *tq = bzalloc(sizeof(*tq));
	tq->id = os_atomic_inc_long(&thread_id_counter);

	if (pthread_mutex_init(&tq->mutex, NULL) != 0)
		goto fail1;
	if (os_sem_init(&tq->sem, 0) != 0)
		goto fail2;
	if (pthread_cond_init(&tq->wait_cond, NULL) != 0)
		goto fail3;
	if (pthread_create(&tq->thread, NULL, tiny_tubular_task_thread, tq) != 0)
		goto fail4;

	return tq;

fail4:
	pthread_cond_destroy(&tq->wait_cond);
fail3:
	os_sem_destroy(tq->sem);
fail2:
	pthread_mutex_destroy(&tq->mutex);
fail1:
	bfree(tq);
	return NULL;
}

bool os_task_queue_queue_task(os_task_queue_t *tq, os_task_t task, void *param)
{
	struct os_task_info ti = {
		task,
		param,
	};

	if (!tq)
		return false;

	pthread_mutex_lock(&tq->mutex);
	deque_push_back(&tq->tasks, &ti, sizeof(ti));
	pthread_mutex_unlock(&tq->mutex);
	os_sem_post(tq->sem);
	return true;
}

static void wait_for_thread(void *data)
{
	struct os_task_wait *wait = data;
	struct os_task_queue *tq = wait->tq;

	/* `wait` is gone once the mutex is released. */
	pthread_mutex_lock(&tq->mutex);
	wait->done = true;
	pthread_cond_broadcast(&tq->wait_cond);
	pthread_mutex_unlock(&tq->mutex);
}

static void stop_thread(void *unused)
{
	exit_thread = true;
	UNUSED_PARAMETER(unused);
}

void os_task_queue_destroy(os_task_queue_t *tq)
{
	if (!tq)
		return;

	os_task_queue_queue_task(tq, stop_thread, NULL);
	pthread_join(tq->thread, NULL);
	pthread_cond_destroy(&tq->wait_cond);
	os_sem_destroy(tq->sem);
	pthread_mutex_destroy(&tq->mutex);
	deque_free(&tq->tasks);
	bfree(tq);
}

bool os_task_queue_wait(os_task_queue_t *tq)
{
	if (!tq)
		return false;

	struct os_task_wait wait = {.tq = tq};
	struct os_task_info ti = {
		wait_for_thread,
		&wait,
	};

	pthread_mutex_lock(&tq->mutex);
	wait.begun_before = tq->tasks_begun;
	deque_push_back(&tq->tasks, &ti, sizeof(ti));
	pthread_mutex_unlock(&tq->mutex);

	os_sem_post(tq->sem);

	pthread_mutex_lock(&tq->mutex);
	while (!wait.done)
		pthread_cond_wait(&tq->wait_cond, &tq->mutex);
	pthread_mutex_unlock(&tq->mutex);

	return wait.tasks_processed;
}

bool os_task_queue_inside(os_task_queue_t *tq)
{
	return tq->id == thread_id;
}

static void *tiny_tubular_task_thread(void *param)
{
	struct os_task_queue *tq = param;
	thread_id = tq->id;

	os_set_thread_name(__func__);

	while (!exit_thread && os_sem_wait(tq->sem) == 0) {
		struct os_task_info ti;

		pthread_mutex_lock(&tq->mutex);
		deque_pop_front(&tq->tasks, &ti, sizeof(ti));
		if (tq->tasks.size && ti.task == wait_for_thread) {
			deque_push_back(&tq->tasks, &ti, sizeof(ti));
			deque_pop_front(&tq->tasks, &ti, sizeof(ti));
		}
		if (tq->tasks.size && ti.task == stop_thread) {
			deque_push_back(&tq->tasks, &ti, sizeof(ti));
			deque_pop_front(&tq->tasks, &ti, sizeof(ti));
		}
		if (ti.task == wait_for_thread) {
			struct os_task_wait *wait = ti.param;
			wait->tasks_processed = tq->tasks_begun != wait->begun_before;
		} else {
			tq->tasks_begun++;
		}
		pthread_mutex_unlock(&tq->mutex);

		ti.task(ti.param);
	}

	return NULL;
}
