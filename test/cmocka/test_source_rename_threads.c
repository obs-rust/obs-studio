/* A source renamed by two threads at once (#7748).
 *
 * Each "rename" signal must carry the old and the new name of one rename.
 * Every requested name is used once, so over all signals each new name comes
 * up once, each old name comes up once, and exactly one name, the final one,
 * is never an old name. A rename that reads the source's name outside the
 * rename lock takes a name of the other thread's rename and breaks that.
 *
 * The filter case has no result to check: it is there for ThreadSanitizer,
 * which reports a log line that reads a name while it is replaced. */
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
#define FILTER_ROUNDS 300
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
	obs_source_t *source;
	obs_source_t *filter;
	os_sem_t *start;
	int index;
};

static const char *type_name(void *unused)
{
	(void)unused;
	return "source rename threads";
}

static void *type_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void type_destroy(void *data)
{
	(void)data;
}

/* The log lines still format the names; only the output is dropped. */
static void quiet_log(int level, const char *format, va_list args, void *param)
{
	(void)level;
	(void)param;
	char line[512];
	vsnprintf(line, sizeof(line), format, args);
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	assert_true(obs_startup("en-US", NULL, NULL));
	struct obs_source_info input = {
		.id = "source_rename_threads_input",
		.type = OBS_SOURCE_TYPE_INPUT,
		.get_name = type_name,
		.create = type_create,
		.destroy = type_destroy,
	};
	struct obs_source_info filter = input;
	filter.id = "source_rename_threads_filter";
	filter.type = OBS_SOURCE_TYPE_FILTER;
	obs_register_source(&input);
	obs_register_source(&filter);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_wait_for_destroy_queue();
	obs_shutdown();
	base_set_log_handler(NULL, NULL);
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
		obs_source_set_name(worker->source, name);
	}
	return NULL;
}

static void check_renames(obs_source_t *source)
{
	assert_non_null(source);
	static struct renames renames;
	memset(&renames, 0, sizeof(renames));
	assert_int_equal(pthread_mutex_init(&renames.mutex, NULL), 0);
	signal_handler_t *signals = obs_source_get_signal_handler(source);
	signal_handler_connect(signals, "rename", renamed, &renames);

	/* Not an event: os_event_signal() wakes one waiter only. */
	os_sem_t *start;
	assert_int_equal(os_sem_init(&start, 0), 0);
	pthread_t threads[THREADS];
	struct worker workers[THREADS];
	for (int i = 0; i < THREADS; i++) {
		workers[i] = (struct worker){.source = source, .start = start, .index = i};
		assert_int_equal(pthread_create(&threads[i], NULL, rename_thread, &workers[i]), 0);
	}
	for (int i = 0; i < THREADS; i++)
		os_sem_post(start);
	for (int i = 0; i < THREADS; i++)
		pthread_join(threads[i], NULL);
	os_sem_destroy(start);
	signal_handler_disconnect(signals, "rename", renamed, &renames);

	int final_name = name_index(obs_source_get_name(source));
	unsigned wrong_new = 0, wrong_prev = 0;
	for (int i = 0; i < NAMES; i++) {
		wrong_new += renames.seen_new[i] != (i == FIRST_NAME ? 0u : 1u);
		wrong_prev += renames.seen_prev[i] != (i == final_name ? 0u : 1u);
	}
	if (wrong_new || wrong_prev)
		fprintf(stderr, "%u new and %u old names do not belong to the signalled rename\n", wrong_new,
			wrong_prev);
	assert_int_equal(renames.signals, THREADS * RENAMES);
	assert_int_equal(renames.unknown, 0);
	assert_true(final_name >= 0);
	assert_int_equal(wrong_new, 0);
	assert_int_equal(wrong_prev, 0);
	pthread_mutex_destroy(&renames.mutex);
}

/* Renamed in the table of public sources. */
static void public_input(void **state)
{
	(void)state;
	obs_source_t *source = obs_source_create("source_rename_threads_input", "first", NULL, NULL);
	check_renames(source);
	obs_source_release(source);
}

/* Renamed in no table. */
static void private_input(void **state)
{
	(void)state;
	obs_source_t *source = obs_source_create_private("source_rename_threads_input", "first", NULL);
	check_renames(source);
	obs_source_release(source);
}

/* Renamed in the table of its canvas. */
static void scene(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("first");
	assert_non_null(scene);
	check_renames(obs_scene_get_source(scene));
	obs_scene_release(scene);
}

static void *filter_thread(void *param)
{
	struct worker *worker = param;
	os_sem_wait(worker->start);
	for (int i = 0; i < FILTER_ROUNDS; i++) {
		obs_source_filter_add(worker->source, worker->filter);
		obs_source_filter_remove(worker->source, worker->filter);
	}
	return NULL;
}

static void filter_log_lines(void **state)
{
	(void)state;
	obs_source_t *source = obs_source_create("source_rename_threads_input", "first", NULL, NULL);
	obs_source_t *filter = obs_source_create_private("source_rename_threads_filter", "filter", NULL);
	assert_non_null(source);
	assert_non_null(filter);

	os_sem_t *start;
	assert_int_equal(os_sem_init(&start, 0), 0);
	struct worker worker = {.source = source, .filter = filter, .start = start};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, filter_thread, &worker), 0);
	os_sem_post(start);
	for (int i = 0; i < FILTER_ROUNDS; i++) {
		char name[32];
		snprintf(name, sizeof(name), "0-%d", i);
		obs_source_set_name(source, name);
		obs_source_set_name(filter, name);
	}
	pthread_join(thread, NULL);
	os_sem_destroy(start);

	assert_int_equal(obs_source_filter_count(source), 0);
	obs_source_release(filter);
	obs_source_release(source);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(public_input, setup, teardown),
		cmocka_unit_test_setup_teardown(private_input, setup, teardown),
		cmocka_unit_test_setup_teardown(scene, setup, teardown),
		cmocka_unit_test_setup_teardown(filter_log_lines, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
