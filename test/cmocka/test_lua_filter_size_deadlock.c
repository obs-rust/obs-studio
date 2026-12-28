/* A script, a size query and the graphics thread wait for each other (#7921).
 *
 *  size query:  obs_source_get_width(parent) held the parent's filter lock and
 *               called the Lua filter's get_width, which waits for the script;
 *  script:      runs, and waits in obs_enter_graphics();
 *  graphics:    draws the parent and waits for its filter lock.
 *
 * A C "gate" source on channel 0 holds the graphics thread in a frame until
 * the script runs and the size query waits for it. Then every thread goes on.
 * Each case runs in a child process that ends itself after a limited wait, so
 * a deadlock is a failure and not a hang. The control runs without the size
 * query. The size query without the filter lock is checked step by step in
 * test_source_size_filter_walk.c.
 *
 * Core video needs a graphics module and an X display on Linux, so the cases
 * skip without one. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

#include <obs.h>
#include <obs-scripting.h>
#include <util/platform.h>
#include <util/threading.h>

#define FILTER_ID "test_lua_size_filter"
#define SIZE 16
#define WAIT_MS 15000
/* The gate gives up long before that: a gate that opens late is an error of the
 * test (RESULT_GATE_FAILED), not a deadlock. */
#define GATE_MS 5000
/* How long the size query has to reach the script's lock. Too short a time can
 * only hide the deadlock, never report one. */
#define QUERY_MS 500

enum result {
	RESULT_OK = 0,
	RESULT_SETUP_FAILED = 1,
	RESULT_DEADLOCK = 2,
	RESULT_WRONG_SIZE = 3,
	RESULT_GATE_FAILED = 4,
};

static const char *lua_script = "\
obs = obslua\n\
local ffi = require(\"ffi\")\n\
ffi.cdef[[void test_lua_script_runs(void);]]\n\
obs.obs_register_source({\n\
	id = \"" FILTER_ID "\",\n\
	type = obs.OBS_SOURCE_TYPE_FILTER,\n\
	output_flags = obs.OBS_SOURCE_VIDEO,\n\
	get_name = function() return \"Lua size filter\" end,\n\
	create = function(settings, source) return {} end,\n\
	get_width = function(data) return 16 end,\n\
	get_height = function(data) return 16 end,\n\
	video_render = function(data, effect) end,\n\
	save = function(data, settings) end,\n\
})\n\
function script_update(settings)\n\
	if obs.obs_data_get_bool(settings, \"enter\") then\n\
		ffi.C.test_lua_script_runs()\n\
		obs.obs_enter_graphics()\n\
		obs.obs_leave_graphics()\n\
	end\n\
end\n";

static volatile bool armed, gate_failed;
static bool with_query, with_backup;
/* One waiter each: os_event_signal() wakes only one. */
static os_event_t *in_frame, *script_runs, *script_done, *ask_size, *query_starts, *query_done;
static obs_source_t *parent;
static obs_script_t *script;
static uint32_t queried_width;

/* Called by the script while it holds its lock. */
EXPORT void test_lua_script_runs(void);
void test_lua_script_runs(void)
{
	os_event_signal(script_runs);
}

static const char *type_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "lua filter size";
}

static void *data_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	return source;
}

static void data_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static uint32_t plain_size(void *data)
{
	UNUSED_PARAMETER(data);
	return SIZE;
}

static void plain_render(void *data, gs_effect_t *effect)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(effect);
}

static void gate_render(void *data, gs_effect_t *effect)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(effect);
	if (!os_atomic_exchange_bool(&armed, false))
		return;
	os_event_signal(in_frame);
	bool ok = os_event_timedwait(script_runs, GATE_MS) == 0;
	if (with_query) {
		os_event_signal(ask_size);
		ok = os_event_timedwait(query_starts, GATE_MS) == 0 && ok;
		os_sleep_ms(QUERY_MS);
	}
	os_atomic_set_bool(&gate_failed, !ok);
}

static void *script_thread(void *unused)
{
	UNUSED_PARAMETER(unused);
	os_event_wait(in_frame);
	obs_data_t *settings = obs_data_create();
	obs_data_set_bool(settings, "enter", true);
	obs_script_update(script, settings);
	obs_data_release(settings);
	os_event_signal(script_done);
	return NULL;
}

static void *query_thread(void *unused)
{
	UNUSED_PARAMETER(unused);
	os_event_wait(ask_size);
	os_event_signal(query_starts);
	if (with_backup) {
		obs_data_array_t *saved = obs_source_backup_filters(parent);
		queried_width = obs_data_array_count(saved) == 1 ? SIZE : 0;
		obs_data_array_release(saved);
	} else {
		queried_width = obs_source_get_width(parent);
	}
	os_event_signal(query_done);
	return NULL;
}

static bool start_video(void)
{
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	return obs_startup("en-US", NULL, NULL) && obs_reset_video(&ovi) == OBS_VIDEO_SUCCESS;
}

static bool load_script(void)
{
	char path[256];
	const char *tmp = getenv("TMPDIR");
	snprintf(path, sizeof(path), "%s/test_lua_filter_size_%d.lua", tmp && *tmp ? tmp : "/tmp", (int)getpid());
	if (!obs_scripting_load() || !os_quick_write_utf8_file(path, lua_script, strlen(lua_script), false))
		return false;
	script = obs_script_create(path, NULL);
	os_unlink(path);
	return script && obs_script_loaded(script);
}

static bool show_sources(void)
{
	struct obs_source_info gate = {
		.id = "lua_filter_size_gate",
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = type_name,
		.create = data_create,
		.destroy = data_destroy,
		.get_width = plain_size,
		.get_height = plain_size,
		.video_render = gate_render,
	};
	struct obs_source_info plain = gate;
	plain.id = "lua_filter_size_plain";
	plain.video_render = plain_render;
	obs_register_source(&gate);
	obs_register_source(&plain);

	obs_source_t *gate_source = obs_source_create(gate.id, "gate", NULL, NULL);
	parent = obs_source_create(plain.id, "parent", NULL, NULL);
	obs_source_t *filter = obs_source_create(FILTER_ID, "filter", NULL, NULL);
	if (!gate_source || !parent || !filter)
		return false;
	obs_source_filter_add(parent, filter);
	obs_set_output_source(0, gate_source);
	obs_set_output_source(1, parent);
	return obs_source_get_width(parent) == SIZE;
}

/* Runs in the child, which exits without tearing down. */
static enum result run_case(void)
{
	pthread_t thread;
	if (os_event_init(&in_frame, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&script_runs, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&script_done, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&ask_size, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&query_starts, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&query_done, OS_EVENT_TYPE_MANUAL) != 0 || !start_video() || !load_script() ||
	    !show_sources())
		return RESULT_SETUP_FAILED;

	if (pthread_create(&thread, NULL, script_thread, NULL) != 0 ||
	    (with_query && pthread_create(&thread, NULL, query_thread, NULL) != 0))
		return RESULT_SETUP_FAILED;
	os_atomic_set_bool(&armed, true);

	const bool script_returned = os_event_timedwait(script_done, WAIT_MS) == 0;
	const bool query_returned = !with_query || os_event_timedwait(query_done, script_returned ? WAIT_MS : 1) == 0;
	fprintf(stderr, "script returned: %d, size query returned: %d\n", script_returned, query_returned);
	if (os_atomic_load_bool(&gate_failed))
		return RESULT_GATE_FAILED;
	if (!script_returned || !query_returned)
		return RESULT_DEADLOCK;
	return !with_query || queried_width == SIZE ? RESULT_OK : RESULT_WRONG_SIZE;
}

static void run_in_child(bool query)
{
	const char *display = getenv("DISPLAY");
	if (!display || !*display)
		skip();

	fflush(stderr);
	pid_t pid = fork();
	assert_true(pid >= 0);
	if (pid == 0) {
		signal(SIGSEGV, SIG_DFL);
		signal(SIGBUS, SIG_DFL);
		signal(SIGABRT, SIG_DFL);
		with_query = query;
		const int result = (int)run_case();
		fflush(stderr);
		_exit(result);
	}
	int status = 0;
	assert_int_equal(waitpid(pid, &status, 0), pid);
	assert_true(WIFEXITED(status));
	assert_int_equal(WEXITSTATUS(status), RESULT_OK);
}

static void a_script_enters_graphics(void **state)
{
	UNUSED_PARAMETER(state);
	run_in_child(false);
}

static void a_script_enters_graphics_during_a_size_query(void **state)
{
	UNUSED_PARAMETER(state);
	run_in_child(true);
}

static void a_script_enters_graphics_during_a_backup(void **state)
{
	UNUSED_PARAMETER(state);
	with_backup = true;
	run_in_child(true);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(a_script_enters_graphics),
		cmocka_unit_test(a_script_enters_graphics_during_a_size_query),
		cmocka_unit_test(a_script_enters_graphics_during_a_backup),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
