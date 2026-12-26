/* Characterize obs_source_backup_filters through the real libobs ABI. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "obs-internal.h"

static obs_source_t *backup_parent;
static unsigned log_count;
static int log_level;
static char log_message[128];

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 2, 0)))
#endif
static void capture_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
	log_count++;
	log_level = level;
	vsnprintf(log_message, sizeof(log_message), format, args);
}

struct mutex_probe {
	pthread_mutex_t *mutex;
	int result;
};

static void *try_parent_mutex(void *data)
{
	struct mutex_probe *probe = data;
	probe->result = pthread_mutex_trylock(probe->mutex);
	if (probe->result == 0)
		pthread_mutex_unlock(probe->mutex);
	return NULL;
}

static void assert_parent_mutex(int expected)
{
	/* A different thread is necessary: filter_mutex is recursive. No sleeps. */
	struct mutex_probe probe = {.mutex = &backup_parent->filter_mutex, .result = -1};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, try_parent_mutex, &probe), 0);
	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_int_equal(probe.result, expected);
}

static const char *probe_name(void *unused)
{
	(void)unused;
	return "filter backup probe";
}

static void *probe_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void probe_destroy(void *data)
{
	(void)data;
}

static const struct obs_source_info parent_info = {
	.id = "backup_parent",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
};

static void null_source_is_rejected(void **unused)
{
	(void)unused;
	log_handler_t old_handler;
	void *old_param;
	base_get_log_handler(&old_handler, &old_param);
	log_count = 0;
	base_set_log_handler(capture_log, NULL);
	obs_data_array_t *array = obs_source_backup_filters(NULL);
	base_set_log_handler(old_handler, old_param);
	assert_null(array);
	assert_int_equal(log_count, 1);
	assert_int_equal(log_level, LOG_DEBUG);
	assert_string_equal(log_message, "obs_source_backup_filters: Null 'source' parameter");
}

static void empty_backups_are_owned_arrays(void **unused)
{
	(void)unused;
	obs_data_array_t *first = obs_source_backup_filters(backup_parent);
	obs_data_array_t *second = obs_source_backup_filters(backup_parent);
	assert_non_null(first);
	assert_non_null(second);
	assert_ptr_not_equal(first, second);
	assert_int_equal(obs_data_array_count(first), 0);
	assert_int_equal(obs_data_array_count(second), 0);
	obs_data_t *item = obs_data_create();
	obs_data_array_push_back(first, item);
	obs_data_release(item);
	assert_int_equal(obs_data_array_count(first), 1);
	assert_int_equal(obs_data_array_count(second), 0);
	assert_int_equal(obs_source_filter_count(backup_parent), 0);
	assert_parent_mutex(0);
	obs_data_array_release(first);
	obs_data_array_release(second);
}

static int setup(void **unused)
{
	(void)unused;
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	obs_register_source(&parent_info);
	backup_parent = obs_source_create_private(parent_info.id, "parent", NULL);
	return backup_parent ? 0 : -1;
}

static int teardown(void **unused)
{
	(void)unused;
	obs_source_release(backup_parent);
	backup_parent = NULL;
	obs_wait_for_destroy_queue();
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(null_source_is_rejected, setup, teardown),
		cmocka_unit_test_setup_teardown(empty_backups_are_owned_arrays, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
