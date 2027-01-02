/* Original obs_find_data_file() (#6207), with its first-hit rule the
 * original C one (oracle_obs_core_setup_rules_data_file_found), next to the
 * private adapters the Rust export goes through
 * (obs-find-data-file-fields.c.h). Both sides search the production data
 * path list of obs-data-paths-fields.c.h (defined once, in data_paths.c)
 * and probe the real filesystem through check_path(); the host's libobs
 * data directory lookup is a recording stand-in. */
#define _NO_CRT_STDIO_INLINE
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

bool oracle_obs_core_setup_rules_data_file_found(bool found);
char *oracle_obs_find_data_file(const char *file);

/* Both fixture paths use this stand-in even when the real Windows host
 * is linked into the same test binary. */
#define find_libobs_data_file oracle_find_data_file_host
#define obs_find_data_file oracle_obs_find_data_file
#define obs_core_setup_rules_data_file_found oracle_obs_core_setup_rules_data_file_found
#include "find-data-file.inc"
#undef obs_core_setup_rules_data_file_found
#undef obs_find_data_file
#include "find_data_file_fields.inc"

size_t obs_data_paths_count(void);
void obs_data_paths_push_copy(const char *path);
void obs_data_paths_erase(size_t index);

/* The stand-in libobs data directory: a fresh bmalloc'd copy of the answer
 * set for the run, or NULL. Each call is counted with the file it was
 * asked for. */
static const char *libobs_answer;
static unsigned libobs_calls;
static const char *libobs_asked;

char *oracle_find_data_file_host(const char *file)
{
	++libobs_calls;
	libobs_asked = file;
	return libobs_answer ? bstrdup(libobs_answer) : NULL;
}
#undef find_libobs_data_file

struct find_data_file_log {
	unsigned errors;
	unsigned others;
	char last[512];
};

#if defined(__GNUC__) || defined(__clang__)
static void find_data_file_capture(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void find_data_file_capture(int level, const char *format, va_list args, void *param)
{
	struct find_data_file_log *log = param;
	if (level == LOG_ERROR) {
		++log->errors;
		vsnprintf(log->last, sizeof(log->last), format, args);
	} else {
		++log->others;
	}
}

static void find_data_file_clear(void)
{
	while (obs_data_paths_count())
		obs_data_paths_erase(obs_data_paths_count() - 1);
}

typedef char *(*find_data_file_fn)(const char *);

/* Runs find (the original when NULL) once for file, from a list holding
 * paths[0..count] (NULL allowed) and libobs answering answer (NULL for a
 * miss). Writes to out what a caller sees: "<null>" or "=" then the
 * returned string, then one line each for the libobs calls and whether it
 * was asked for the caller's own pointer, the error and other log counts,
 * the last error, the list length after the call and the allocations left
 * once the result is freed. False when out is too small. */
bool oracle_find_data_file_run(find_data_file_fn find, const char *answer, const char *const *paths, size_t count,
			       const char *file, char *out, size_t size);
bool oracle_find_data_file_run(find_data_file_fn find, const char *answer, const char *const *paths, size_t count,
			       const char *file, char *out, size_t size)
{
	if (!find)
		find = oracle_obs_find_data_file;
	find_data_file_clear();
	for (size_t i = 0; i < count; i++)
		obs_data_paths_push_copy(paths[i]);

	libobs_answer = answer;
	libobs_calls = 0;
	libobs_asked = NULL;
	struct find_data_file_log log = {0};
	log_handler_t previous;
	void *previous_param;
	base_get_log_handler(&previous, &previous_param);
	base_set_log_handler(find_data_file_capture, &log);

	long before = bnum_allocs();
	char *result = find(file);
	size_t listed = obs_data_paths_count();
	int n = snprintf(out, size, "%s%s\nlibobs %u %s\nerrors %u others %u\nlast %s\nlist %zu\n",
			 result ? "=" : "<null>", result ? result : "", libobs_calls,
			 libobs_asked == file ? "same" : "other", log.errors, log.others, log.last, listed);
	bfree(result);
	long left = bnum_allocs() - before;

	base_set_log_handler(previous, previous_param);
	libobs_answer = NULL;
	find_data_file_clear();

	if (n < 0 || (size_t)n >= size)
		return false;
	int m = snprintf(out + n, size - (size_t)n, "allocs %ld\n", left);
	return m >= 0 && (size_t)m < size - (size_t)n;
}
