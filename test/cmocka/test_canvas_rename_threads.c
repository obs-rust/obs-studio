/* A canvas renamed by two threads at once (#7768).
 *
 * Each "rename" and "canvas_rename" signal must carry the old and the new
 * name of one rename. Every requested name is used once, so over all signals
 * each new name comes up once, each old name comes up once, and exactly one
 * name, the final one, is never an old name. A rename that reads the canvas's
 * name outside the rename lock takes a name of the other thread's rename and
 * breaks that. test_source_rename_threads is the same test for a source. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>
#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define THREADS 2
#define RENAMES 1000
/* The names "0-0" to "1-999", then the first name. */
#define NAMES (THREADS * RENAMES + 1)
#define FIRST_NAME (NAMES - 1)

struct renames {
	pthread_mutex_t mutex;
	unsigned seen_new[NAMES];
	unsigned seen_prev[NAMES];
	unsigned signals;
	unsigned unknown;
};

struct worker {
	obs_canvas_t *canvas;
	os_sem_t *start;
	int index;
};

static int setup(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_wait_for_destroy_queue();
	obs_shutdown();
	return 0;
}

static int name_index(const char *name)
{
	int thread, rename;
	if (!name)
		return -1;
	if (strcmp(name, "first") == 0)
		return FIRST_NAME;
	if (sscanf(name, "%d-%d", &thread, &rename) != 2 || thread < 0 || thread >= THREADS || rename < 0 ||
	    rename >= RENAMES)
		return -1;
	return thread * RENAMES + rename;
}

static void renamed(void *param, calldata_t *data)
{
	struct renames *renames = param;
	int new_name = name_index(calldata_string(data, "new_name"));
	int prev_name = name_index(calldata_string(data, "prev_name"));

	pthread_mutex_lock(&renames->mutex);
	renames->signals++;
	if (new_name < 0 || prev_name < 0) {
		renames->unknown++;
	} else {
		renames->seen_new[new_name]++;
		renames->seen_prev[prev_name]++;
	}
	pthread_mutex_unlock(&renames->mutex);
}

static void *rename_thread(void *param)
{
	struct worker *worker = param;
	os_sem_wait(worker->start);
	for (int i = 0; i < RENAMES; i++) {
		char name[32];
		snprintf(name, sizeof(name), "%d-%d", worker->index, i);
		obs_canvas_set_name(worker->canvas, name);
	}
	return NULL;
}

static void check_signals(const struct renames *renames, const char *signal, int final_name)
{
	unsigned wrong_new = 0, wrong_prev = 0;
	for (int i = 0; i < NAMES; i++) {
		wrong_new += renames->seen_new[i] != (i == FIRST_NAME ? 0u : 1u);
		wrong_prev += renames->seen_prev[i] != (i == final_name ? 0u : 1u);
	}
	if (wrong_new || wrong_prev)
		fprintf(stderr, "%s: %u new and %u old names do not belong to the signalled rename\n", signal,
			wrong_new, wrong_prev);
	assert_int_equal(renames->signals, THREADS * RENAMES);
	assert_int_equal(renames->unknown, 0);
	assert_int_equal(wrong_new, 0);
	assert_int_equal(wrong_prev, 0);
}

static void check_renames(obs_canvas_t *canvas, bool public)
{
	assert_non_null(canvas);
	static struct renames local, global;
	memset(&local, 0, sizeof(local));
	memset(&global, 0, sizeof(global));
	assert_int_equal(pthread_mutex_init(&local.mutex, NULL), 0);
	assert_int_equal(pthread_mutex_init(&global.mutex, NULL), 0);
	signal_handler_t *signals = obs_canvas_get_signal_handler(canvas);
	signal_handler_connect(signals, "rename", renamed, &local);
	signal_handler_connect(obs_get_signal_handler(), "canvas_rename", renamed, &global);

	/* Not an event: os_event_signal() wakes one waiter only. */
	os_sem_t *start;
	assert_int_equal(os_sem_init(&start, 0), 0);
	pthread_t threads[THREADS];
	struct worker workers[THREADS];
	for (int i = 0; i < THREADS; i++) {
		workers[i] = (struct worker){.canvas = canvas, .start = start, .index = i};
		assert_int_equal(pthread_create(&threads[i], NULL, rename_thread, &workers[i]), 0);
	}
	for (int i = 0; i < THREADS; i++)
		os_sem_post(start);
	for (int i = 0; i < THREADS; i++)
		pthread_join(threads[i], NULL);
	os_sem_destroy(start);
	signal_handler_disconnect(signals, "rename", renamed, &local);
	signal_handler_disconnect(obs_get_signal_handler(), "canvas_rename", renamed, &global);

	int final_name = name_index(obs_canvas_get_name(canvas));
	assert_true(final_name >= 0);
	check_signals(&local, "rename", final_name);
	if (public)
		check_signals(&global, "canvas_rename", final_name);
	else
		assert_int_equal(global.signals, 0);
	pthread_mutex_destroy(&local.mutex);
	pthread_mutex_destroy(&global.mutex);
}

/* Renamed in the table of named canvases. */
static void public_canvas(void **state)
{
	(void)state;
	obs_canvas_t *canvas = obs_canvas_create("first", NULL, 0);
	check_renames(canvas, true);
	obs_canvas_remove(canvas);
	obs_canvas_release(canvas);
}

/* Renamed in no table. */
static void private_canvas(void **state)
{
	(void)state;
	obs_canvas_t *canvas = obs_canvas_create_private("first", NULL, 0);
	check_renames(canvas, false);
	obs_canvas_release(canvas);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(public_canvas, setup, teardown),
		cmocka_unit_test_setup_teardown(private_canvas, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
