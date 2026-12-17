/* Test-only oracle: libobs/obs-core-modules-loader-win.c.h (#7073), the
 * Windows core module loader, over the fake host declared in
 * core_module_loader_win_host.h. The driver sets the module table, the find
 * results and the fakes' answers, runs the reference and leaves the ordered
 * trace and the find and log counts behind for the parity test, which runs
 * the same scenario through the Rust core.
 *
 * The reference keeps the loop, its order, the break on a missing module and
 * the cleanup order; the adapter the hybrid keeps is compiled in
 * core_module_loader_win_adapter_windows.c, so its path, find and log steps
 * run against the same fakes. Windows-only. */
#define _NO_CRT_STDIO_INLINE
#include "core_module_loader_win_host.h"

#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>

void oracle_core_module_loader_load(obs_find_module_callback2_t callback, void *data);
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* The generated obs-core-modules.c.in is not part of the oracle archive, so
 * the table the reference and the adapter read is defined here. The count the
 * adapter returns is unused: the reference's core_module_loader_count() is
 * renamed to the scenario count below, which is writable between runs. */
const char *obs_core_modules[4];
const unsigned int obs_core_modules_count = 0;

#define ORACLE_CORE_MODULE_LOADER_TRACE_MAX 64
#define ORACLE_CORE_MODULE_LOADER_EVENT_MAX 256

static char loader_trace_events[ORACLE_CORE_MODULE_LOADER_TRACE_MAX][ORACLE_CORE_MODULE_LOADER_EVENT_MAX];
static size_t loader_trace_len;
static size_t loader_find_count;
static size_t loader_log_count;
static unsigned int loader_module_count;
static size_t loader_find_fail_index = (size_t)-1;

void oracle_core_module_loader_trace(const char *event)
{
	size_t len;

	if (loader_trace_len >= ORACLE_CORE_MODULE_LOADER_TRACE_MAX)
		return;
	len = strlen(event);
	if (len >= ORACLE_CORE_MODULE_LOADER_EVENT_MAX)
		len = ORACLE_CORE_MODULE_LOADER_EVENT_MAX - 1;
	memcpy(loader_trace_events[loader_trace_len], event, len);
	loader_trace_events[loader_trace_len][len] = '\0';
	loader_trace_len++;
}

size_t oracle_core_module_loader_trace_len(void)
{
	return loader_trace_len;
}

const char *oracle_core_module_loader_trace_at(size_t index)
{
	return index < loader_trace_len ? loader_trace_events[index] : "";
}

/* The fake os_get_abs_path_ptr(): "../../core/x" becomes "C:\obs\core\x", so
 * the reference's backslash-to-forward-slash step has work to do. The
 * returned path is bmalloc()'d, as the real one is, and the adapter frees it
 * with bfree(). */
char *oracle_core_module_loader_abs_path(const char *path)
{
	char event[ORACLE_CORE_MODULE_LOADER_EVENT_MAX];
	const char *tail = path;
	size_t len;
	char *out;

	snprintf(event, sizeof event, "abs_path|%s", path);
	oracle_core_module_loader_trace(event);

	if (strncmp(tail, "../../", 6) == 0)
		tail += 6;
	len = strlen("C:\\obs\\") + strlen(tail) + 1;
	out = bmalloc(len);
	snprintf(out, len, "C:\\obs\\%s", tail);
	for (char *p = out + strlen("C:\\obs\\"); *p; p++) {
		if (*p == '/')
			*p = '\\';
	}
	return out;
}

/* The fake find_core_module(): records the info the adapter built and fails
 * the scenario's chosen call. */
bool oracle_core_module_loader_find(struct obs_runtime_module_info *info, obs_find_module_callback2_t callback,
				    void *data)
{
	char event[ORACLE_CORE_MODULE_LOADER_EVENT_MAX];
	size_t index = loader_find_count++;

	UNUSED_PARAMETER(callback);
	UNUSED_PARAMETER(data);
	snprintf(event, sizeof event, "find|%s|%d|%s|%s", info->name, (int)info->type, info->path_info.binary,
		 info->path_info.data);
	oracle_core_module_loader_trace(event);
	return index != loader_find_fail_index;
}

/* The fake blog(): keeps the level and the formatted message. */
void oracle_core_module_loader_blog(int level, const char *format, ...)
{
	char message[ORACLE_CORE_MODULE_LOADER_EVENT_MAX];
	char event[ORACLE_CORE_MODULE_LOADER_EVENT_MAX];
	va_list args;

	va_start(args, format);
	vsnprintf(message, sizeof message, format, args);
	va_end(args);
	snprintf(event, sizeof event, "log|%d|%s", level, message);
	oracle_core_module_loader_trace(event);
	loader_log_count++;
}

/* The scenario's module count, in place of the adapter's table count. */
static unsigned int oracle_core_module_loader_count(void)
{
	return loader_module_count;
}

static void reset_host(void)
{
	loader_trace_len = 0;
	loader_find_count = 0;
	loader_log_count = 0;
	loader_module_count = 0;
	loader_find_fail_index = (size_t)-1;
	for (size_t i = 0; i < sizeof obs_core_modules / sizeof obs_core_modules[0]; i++)
		obs_core_modules[i] = NULL;
}

void oracle_core_module_loader_run(int scenario)
{
	reset_host();

	switch (scenario) {
	case ORACLE_CORE_MODULE_LOADER_ONE:
		loader_module_count = 1;
		obs_core_modules[0] = "obs";
		break;
	case ORACLE_CORE_MODULE_LOADER_TWO:
		loader_module_count = 2;
		obs_core_modules[0] = "obs";
		obs_core_modules[1] = "obs-ffmpeg";
		break;
	case ORACLE_CORE_MODULE_LOADER_STOPS_FIRST:
		loader_module_count = 2;
		obs_core_modules[0] = "obs";
		obs_core_modules[1] = "obs-ffmpeg";
		loader_find_fail_index = 0;
		break;
	case ORACLE_CORE_MODULE_LOADER_STOPS_SECOND:
		loader_module_count = 2;
		obs_core_modules[0] = "obs";
		obs_core_modules[1] = "obs-ffmpeg";
		loader_find_fail_index = 1;
		break;
	case ORACLE_CORE_MODULE_LOADER_EMPTY:
		break;
	default:
		break;
	}

	oracle_core_module_loader_load(NULL, NULL);
}

size_t oracle_core_module_loader_find_count(void)
{
	return loader_find_count;
}

size_t oracle_core_module_loader_log_count(void)
{
	return loader_log_count;
}

/* ---- the file under test -------------------------------------------- */

/* The reference's count reads the scenario count, not the adapter's table
 * count; the adapter's own core_module_loader_count() stays compiled but
 * unused. */
#define load_core_modules oracle_core_module_loader_load
#define core_module_loader_count oracle_core_module_loader_count
void oracle_core_module_loader_load(obs_find_module_callback2_t callback, void *data);
#include "libobs/obs-core-modules-loader-win.c.h"
#undef core_module_loader_count
#undef load_core_modules
