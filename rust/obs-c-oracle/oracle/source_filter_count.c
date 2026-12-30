/* Tier 3 uses the original getter and adapter over the real private layout. */
#include <stddef.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#define obs_source_filter_count oracle_obs_source_filter_count
#include "obs-source-filter-count.c.h"
#undef obs_source_filter_count
#include "source_filter_count_fields.inc"
/* The one definition, for the test binaries, of the shared list adapters. */
#include "source_filter_list_fields.inc"

struct filter_count_fixture {
	struct obs_source source;
	struct obs_source before;
};

void *oracle_filter_count_new(size_t count);
void *oracle_filter_count_new(size_t count)
{
	struct filter_count_fixture *fixture = calloc(1, sizeof(*fixture));
	if (fixture) {
		/* The count locks filter_mutex (#7746); a zeroed one is not a
		 * mutex outside glibc. */
		if (pthread_mutex_init(&fixture->source.filter_mutex, NULL) != 0) {
			free(fixture);
			return NULL;
		}
		fixture->source.filters.num = count;
		memcpy(&fixture->before, &fixture->source, sizeof(fixture->source));
	}
	return fixture;
}

void oracle_filter_count_free(void *fixture);
void oracle_filter_count_free(void *fixture)
{
	struct filter_count_fixture *owned = fixture;
	pthread_mutex_destroy(&owned->source.filter_mutex);
	free(owned);
}

bool oracle_filter_count_unchanged(const void *handle);
bool oracle_filter_count_unchanged(const void *handle)
{
	const struct filter_count_fixture *fixture = handle;
	/* Every field but the mutex, whose lock and unlock may change its state. */
	struct obs_source after;
	memcpy(&after, &fixture->source, sizeof(after));
	memcpy(&after.filter_mutex, &fixture->before.filter_mutex, sizeof(after.filter_mutex));
	return memcmp(&after, &fixture->before, sizeof(after)) == 0;
}

struct filter_count_log {
	unsigned count;
	int level;
	char message[256];
};
#if defined(__GNUC__) || defined(__clang__)
static void filter_count_capture(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void filter_count_capture(int level, const char *format, va_list args, void *param)
{
	struct filter_count_log *log = param;
	log->count++;
	log->level = level;
	vsnprintf(log->message, sizeof(log->message), format, args);
}

typedef size_t (*filter_count_getter)(const obs_source_t *);
typedef void (*filter_count_get_log)(log_handler_t *, void **);
typedef void (*filter_count_set_log)(log_handler_t, void *);
bool oracle_filter_count_logs(filter_count_getter getter, filter_count_get_log get, filter_count_set_log set);
bool oracle_filter_count_logs(filter_count_getter getter, filter_count_get_log get, filter_count_set_log set)
{
	log_handler_t old;
	void *param;
	get(&old, &param);
	struct filter_count_log r = {0}, c = {0};
	set(filter_count_capture, &r);
	size_t rust_value = getter(NULL);
	set(filter_count_capture, &c);
	size_t c_value = oracle_obs_source_filter_count(NULL);
	set(old, param);
	return rust_value == 0 && c_value == 0 && r.count == 1 && c.count == 1 && r.level == LOG_DEBUG &&
	       c.level == LOG_DEBUG && strcmp(r.message, "obs_source_filter_count: Null 'source' parameter") == 0 &&
	       strcmp(r.message, c.message) == 0;
}
