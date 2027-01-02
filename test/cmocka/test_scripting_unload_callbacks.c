/* obs_scripting_unload() while video runs (#7947).
 *
 * A script's tick callback only marks itself removed when its script is
 * destroyed; libobs drops it the next time it calls it. obs_scripting_unload()
 * then frees every removed callback, so a callback that libobs has not called
 * since is freed while it is still in libobs' list, and the next frame calls
 * freed memory.
 *
 * Each scenario loads a real Lua or Python script that adds a tick callback
 * (or, for Lua, a main render callback, which Lua removes on its own path),
 * waits until libobs calls it, and then parks the graphics thread in a source's
 * video_tick (after the tick callbacks, with no libobs lock held). While it is
 * parked, the script is destroyed and scripting unloaded, so no tick runs in
 * between. The test then fills the freed blocks with zeros, which reads as
 * "not removed" with a NULL script, and lets the graphics thread go on. A
 * callback still in the list crashes the child on the next frame; under ASan
 * it is reported as a heap-use-after-free either way. Each scenario runs in a
 * child process with a watchdog.
 *
 * Signal callbacks (the scenarios named *_signal_*) have the same lifetime: a
 * destroyed script's signal callback stayed connected until its signal next
 * fired, and obs_scripting_unload() freed it before that. Those scenarios
 * connect a script to a source's "rename" signal, or a global callback to the
 * core signal handler, see it called once, destroy the script, unload, refill
 * the freed blocks and rename the source again. One more scenario releases the
 * source between the destroy and the unload: its handler must stay valid until
 * the unload disconnects the callback.
 *
 * Core video needs a graphics module and libobs needs an X display on Linux,
 * so the tests skip without one (run under xvfb-run). */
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
#include <obs-module.h>
#include <obs-scripting.h>
#include <util/bmem.h>
#include <util/dstr.h>
#include <util/platform.h>
#include <util/threading.h>

/* How long any single wait may take. */
#define WAIT_TIMEOUT_MS 10000
/* Watchdog for the whole child. */
#define CHILD_TIMEOUT_MS 60000
/* Frames to run after the unload. */
#define FRAMES_AFTER_UNLOAD 10

static const char *lua_text = "obs = obslua\n"
			      "\n"
			      "function on_tick(seconds)\n"
			      "    obs.script_log(obs.LOG_INFO, 'ticked')\n"
			      "end\n"
			      "\n"
			      "function script_load(settings)\n"
			      "    obs.obs_add_tick_callback(on_tick)\n"
			      "end\n";

/* The same with a main render callback, which Lua removes on its own path. */
static const char *lua_render_text = "obs = obslua\n"
				     "\n"
				     "function on_render(cx, cy)\n"
				     "    obs.script_log(obs.LOG_INFO, 'ticked')\n"
				     "end\n"
				     "\n"
				     "function script_load(settings)\n"
				     "    obs.obs_add_main_render_callback(on_render)\n"
				     "end\n";

static const char *python_text = "import obspython as obs\n"
				 "\n"
				 "def on_tick(seconds):\n"
				 "    obs.script_log(obs.LOG_INFO, 'ticked')\n"
				 "\n"
				 "def script_load(settings):\n"
				 "    obs.obs_add_tick_callback(on_tick)\n";

/* Signal scenarios: the script finds this source by name. */
#define SIGNAL_TARGET "test_scripting_unload_signal_target"

static const char *lua_signal_text = "obs = obslua\n"
				     "\n"
				     "function on_signal(cd)\n"
				     "    obs.script_log(obs.LOG_INFO, 'ticked')\n"
				     "end\n"
				     "\n"
				     "function script_load(settings)\n"
				     "    local source = obs.obs_get_source_by_name('" SIGNAL_TARGET "')\n"
				     "    local handler = obs.obs_source_get_signal_handler(source)\n"
				     "    obs.signal_handler_connect(handler, 'rename', on_signal)\n"
				     "    obs.obs_source_release(source)\n"
				     "end\n";

static const char *lua_global_signal_text =
	"obs = obslua\n"
	"\n"
	"function on_signal(signal, cd)\n"
	"    if signal == 'source_rename' then\n"
	"        obs.script_log(obs.LOG_INFO, 'ticked')\n"
	"    end\n"
	"end\n"
	"\n"
	"function script_load(settings)\n"
	"    obs.signal_handler_connect_global(obs.obs_get_signal_handler(), on_signal)\n"
	"end\n";

static const char *python_signal_text = "import obspython as obs\n"
					"\n"
					"def on_signal(cd):\n"
					"    obs.script_log(obs.LOG_INFO, 'ticked')\n"
					"\n"
					"def script_load(settings):\n"
					"    source = obs.obs_get_source_by_name('" SIGNAL_TARGET "')\n"
					"    handler = obs.obs_source_get_signal_handler(source)\n"
					"    obs.signal_handler_connect(handler, 'rename', on_signal)\n"
					"    obs.obs_source_release(source)\n";

static const char *python_global_signal_text =
	"import obspython as obs\n"
	"\n"
	"def on_signal(signal, cd):\n"
	"    if signal == 'source_rename':\n"
	"        obs.script_log(obs.LOG_INFO, 'ticked')\n"
	"\n"
	"def script_load(settings):\n"
	"    obs.signal_handler_connect_global(obs.obs_get_signal_handler(), on_signal)\n";

enum scenario {
	/* A tick or main render callback, with the graphics thread parked. */
	SCENARIO_FRAME,
	/* A signal callback; the source is renamed after the unload. */
	SCENARIO_SIGNAL,
	/* A signal callback whose source is destroyed before the unload. */
	SCENARIO_SIGNAL_SOURCE_GONE,
};

enum result {
	RESULT_OK = 0,
	RESULT_SETUP_FAILED = 1,
	RESULT_SCRIPT_FAILED = 2,
	RESULT_NOT_CALLED = 3,
	RESULT_NOT_PARKED = 4,
	RESULT_NO_FRAMES = 5,
};

static char *script_path;
static enum scenario scenario;

static volatile long script_ticks;
static volatile long source_ticks;
static volatile long renders;
static volatile bool park_armed;
static os_event_t *parked;
static os_event_t *release;

static void script_log(void *param, obs_script_t *s, int lvl, const char *msg)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(s);

	if (strstr(msg, "ticked"))
		os_atomic_inc_long(&script_ticks);
	else if (lvl <= LOG_WARNING)
		fprintf(stderr, "script: %s\n", msg);
}

/* ---- the source that parks the graphics thread ---- */

static const char *park_get_name(void *type_data)
{
	UNUSED_PARAMETER(type_data);
	return "park";
}

static void *park_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	return source;
}

static void park_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static uint32_t park_get_size(void *data)
{
	UNUSED_PARAMETER(data);
	return 0;
}

/* Runs on the graphics thread after the tick callbacks of the frame. */
static void park_video_tick(void *data, float seconds)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(seconds);

	os_atomic_inc_long(&source_ticks);
	if (!os_atomic_exchange_bool(&park_armed, false))
		return;

	os_event_signal(parked);
	os_event_timedwait(release, WAIT_TIMEOUT_MS);
}

static struct obs_source_info park_source = {
	.id = "test_scripting_unload_park",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = park_get_name,
	.create = park_create,
	.destroy = park_destroy,
	.get_width = park_get_size,
	.get_height = park_get_size,
	.video_tick = park_video_tick,
};

/* Counts the frames whose main texture libobs renders. */
static void count_render(void *param, uint32_t cx, uint32_t cy)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(cx);
	UNUSED_PARAMETER(cy);
	os_atomic_inc_long(&renders);
}

/* ---- helpers ---- */

static bool wait_count(volatile long *count, long target)
{
	for (int i = 0; i < WAIT_TIMEOUT_MS / 10; i++) {
		if (os_atomic_load_long(count) >= target)
			return true;
		os_sleep_ms(10);
	}
	return false;
}

/* Hands the blocks that obs_scripting_unload() just freed back out, zeroed.
 * The allocator returns a freed block of the same size first, and the freeing
 * thread's cache is this one. */
static void reuse_freed_blocks(void)
{
	for (size_t size = 8; size <= 1024; size += 8) {
		for (int i = 0; i < 16; i++)
			bzalloc(size); /* kept until the child exits */
	}
}

static bool init_core(void)
{
	if (!obs_startup("en-US", NULL, NULL))
		return false;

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
		.adapter = 0,
		.gpu_conversion = false,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "obs_reset_video failed: %d\n", ret);
		return false;
	}
	return true;
}

/* Renames the source until the script's callback has been called once (Lua
 * connects on its deferred-call thread). */
static bool rename_until_called(obs_source_t *target)
{
	for (int i = 0; i < WAIT_TIMEOUT_MS / 10; i++) {
		char name[64];
		snprintf(name, sizeof(name), SIGNAL_TARGET "_%d", i);
		obs_source_set_name(target, name);
		if (os_atomic_load_long(&script_ticks) >= 1)
			return true;
		os_sleep_ms(10);
	}
	return false;
}

static enum result run_signal_scenario(void)
{
	if (!init_core())
		return RESULT_SETUP_FAILED;

	obs_register_source(&park_source);
	obs_source_t *target = obs_source_create(park_source.id, SIGNAL_TARGET, NULL, NULL);
	if (!target)
		return RESULT_SETUP_FAILED;

	obs_scripting_set_log_callback(script_log, NULL);
	if (!obs_scripting_load())
		return RESULT_SCRIPT_FAILED;
	obs_script_t *script = obs_script_create(script_path, NULL);
	if (!script || !obs_script_loaded(script)) {
		fprintf(stderr, "the script did not load\n");
		return RESULT_SCRIPT_FAILED;
	}
	if (!rename_until_called(target)) {
		fprintf(stderr, "the script's callback was never called\n");
		return RESULT_NOT_CALLED;
	}

	obs_script_destroy(script);
	if (scenario == SCENARIO_SIGNAL_SOURCE_GONE) {
		obs_source_remove(target);
		obs_source_release(target);
		target = NULL;
	}
	obs_scripting_unload();
	reuse_freed_blocks();

	/* A callback still connected is called here, on freed memory. */
	if (target) {
		obs_source_set_name(target, SIGNAL_TARGET "_after_unload");
		obs_source_remove(target);
		obs_source_release(target);
	}
	obs_source_t *other = obs_source_create(park_source.id, SIGNAL_TARGET "_other", NULL, NULL);
	obs_source_set_name(other, SIGNAL_TARGET "_other_renamed");
	obs_source_remove(other);
	obs_source_release(other);

	obs_shutdown();
	return RESULT_OK;
}

static enum result run_scenario(void)
{
	if (scenario != SCENARIO_FRAME)
		return run_signal_scenario();

	if (os_event_init(&parked, OS_EVENT_TYPE_MANUAL) != 0 || os_event_init(&release, OS_EVENT_TYPE_MANUAL) != 0)
		return RESULT_SETUP_FAILED;
	if (!init_core())
		return RESULT_SETUP_FAILED;

	obs_register_source(&park_source);
	obs_source_t *park = obs_source_create_private(park_source.id, "park", NULL);
	if (!park)
		return RESULT_SETUP_FAILED;
	obs_add_main_render_callback(count_render, NULL);
	if (!wait_count(&source_ticks, 2) || !wait_count(&renders, 2))
		return RESULT_NO_FRAMES;

	obs_scripting_set_log_callback(script_log, NULL);
	if (!obs_scripting_load())
		return RESULT_SCRIPT_FAILED;
	obs_script_t *script = obs_script_create(script_path, NULL);
	if (!script || !obs_script_loaded(script)) {
		fprintf(stderr, "the script did not load\n");
		return RESULT_SCRIPT_FAILED;
	}
	if (!wait_count(&script_ticks, 1)) {
		fprintf(stderr, "the script's callback was never called\n");
		return RESULT_NOT_CALLED;
	}

	/* No tick callback runs from here until the release. */
	os_atomic_set_bool(&park_armed, true);
	if (os_event_timedwait(parked, WAIT_TIMEOUT_MS) != 0)
		return RESULT_NOT_PARKED;

	obs_script_destroy(script);
	obs_scripting_unload();
	reuse_freed_blocks();

	const long frames = os_atomic_load_long(&source_ticks);
	const long rendered = os_atomic_load_long(&renders);
	os_event_signal(release);
	if (!wait_count(&source_ticks, frames + FRAMES_AFTER_UNLOAD) ||
	    !wait_count(&renders, rendered + FRAMES_AFTER_UNLOAD)) {
		fprintf(stderr, "video stopped after the unload\n");
		return RESULT_NO_FRAMES;
	}

	obs_remove_main_render_callback(count_render, NULL);

	obs_source_release(park);
	obs_shutdown();
	return RESULT_OK;
}

static int run_in_child(void)
{
	fflush(stderr);
	pid_t pid = fork();
	if (pid == 0) {
		signal(SIGSEGV, SIG_DFL);
		signal(SIGBUS, SIG_DFL);
		signal(SIGILL, SIG_DFL);
		signal(SIGFPE, SIG_DFL);
		signal(SIGABRT, SIG_DFL);
		int r = (int)run_scenario();
		fflush(stderr);
		_exit(r);
	}
	if (pid < 0) {
		fprintf(stderr, "fork failed\n");
		fail();
	}

	int status = 0;
	pid_t r = 0;
	for (int i = 0; i < CHILD_TIMEOUT_MS / 10; i++) {
		r = waitpid(pid, &status, WNOHANG);
		if (r != 0)
			break;
		os_sleep_ms(10);
	}
	if (r == 0) {
		kill(pid, SIGKILL);
		waitpid(pid, &status, 0);
		fprintf(stderr, "%s did not finish within %d ms\n", script_path, CHILD_TIMEOUT_MS);
		fail();
	}
	if (WIFSIGNALED(status)) {
		fprintf(stderr, "%s: the child crashed with signal %d after the unload\n", script_path,
			WTERMSIG(status));
		fail();
	}
	return WEXITSTATUS(status);
}

static void expect_ok_in(enum scenario which, const char *extension, const char *text)
{
	scenario = which;
	const char *display = getenv("DISPLAY");
	if (!display || !*display)
		skip();

	struct dstr path = {0};
	const char *tmp = getenv("TMPDIR");
	dstr_printf(&path, "%s/test_scripting_unload_callbacks_%d.%s", tmp && *tmp ? tmp : "/tmp", (int)getpid(),
		    extension);
	if (!os_quick_write_utf8_file(path.array, text, strlen(text), false)) {
		fprintf(stderr, "could not write %s\n", path.array);
		dstr_free(&path);
		fail();
	}
	script_path = path.array;

	int r = run_in_child();
	os_unlink(path.array);
	dstr_free(&path);
	script_path = NULL;

	if (r == RESULT_SETUP_FAILED)
		skip();
	assert_int_equal(r, RESULT_OK);
}

static void expect_ok(const char *extension, const char *text)
{
	expect_ok_in(SCENARIO_FRAME, extension, text);
}

#ifdef TEST_LUA
/* A destroyed Lua script's tick callback leaves libobs before it is freed. */
static void lua_unload_takes_tick_callbacks_out_of_libobs(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok("lua", lua_text);
}

/* A destroyed Lua script's main render callback leaves libobs before it is
 * freed, and rendering goes on after the unload. */
static void lua_unload_takes_render_callbacks_out_of_libobs(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok("lua", lua_render_text);
}

/* A destroyed Lua script's signal callback is disconnected before it is
 * freed. */
static void lua_unload_disconnects_signal_callbacks(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok_in(SCENARIO_SIGNAL, "lua", lua_signal_text);
}

/* The same for a global callback on the core signal handler. */
static void lua_unload_disconnects_global_signal_callbacks(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok_in(SCENARIO_SIGNAL, "lua", lua_global_signal_text);
}

/* The source goes first: its handler stays valid for the disconnect. */
static void lua_unload_disconnects_signal_callbacks_of_destroyed_sources(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok_in(SCENARIO_SIGNAL_SOURCE_GONE, "lua", lua_signal_text);
}
#endif

#ifdef TEST_PYTHON
/* The same for Python. */
static void python_unload_takes_tick_callbacks_out_of_libobs(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok("py", python_text);
}

static void python_unload_disconnects_signal_callbacks(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok_in(SCENARIO_SIGNAL, "py", python_signal_text);
}

static void python_unload_disconnects_global_signal_callbacks(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok_in(SCENARIO_SIGNAL, "py", python_global_signal_text);
}

static void python_unload_disconnects_signal_callbacks_of_destroyed_sources(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok_in(SCENARIO_SIGNAL_SOURCE_GONE, "py", python_signal_text);
}
#endif

int main(void)
{
	const struct CMUnitTest tests[] = {
#ifdef TEST_LUA
		cmocka_unit_test(lua_unload_takes_tick_callbacks_out_of_libobs),
		cmocka_unit_test(lua_unload_takes_render_callbacks_out_of_libobs),
		cmocka_unit_test(lua_unload_disconnects_signal_callbacks),
		cmocka_unit_test(lua_unload_disconnects_global_signal_callbacks),
		cmocka_unit_test(lua_unload_disconnects_signal_callbacks_of_destroyed_sources),
#endif
#ifdef TEST_PYTHON
		cmocka_unit_test(python_unload_takes_tick_callbacks_out_of_libobs),
		cmocka_unit_test(python_unload_disconnects_signal_callbacks),
		cmocka_unit_test(python_unload_disconnects_global_signal_callbacks),
		cmocka_unit_test(python_unload_disconnects_signal_callbacks_of_destroyed_sources),
#endif
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
