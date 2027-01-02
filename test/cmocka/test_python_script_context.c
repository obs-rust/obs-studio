/* Which script a Python call belongs to, and loading a script while another
 * one ticks (#7946, #7948).
 *
 * obs-scripting keeps the script that is running in a variable. Python can
 * hand the GIL to another thread in the middle of a call, so with one variable
 * for all threads a script could be taken for another one, or for none.
 *
 * python_tick() holds the list of tick scripts locked while the scripts run.
 * Loading a script waited for that lock with the GIL held, so a tick that had
 * handed the GIL over could never get it back.
 *
 * Every case loads real Python scripts through obs-scripting. The scripts wait
 * for each other with threading.Event, which hands the GIL over, so the order
 * does not depend on timing. Each case runs in a child process with a limit: a
 * deadlock or a crash is a failure, not a hang.
 *
 * libobs needs an X display on Linux, so the tests skip without one (run under
 * xvfb-run). */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE /* RTLD_NEXT, dladdr() */
#endif

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <dlfcn.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

#include <obs.h>
#include <obs-scripting.h>
#include <util/dstr.h>
#include <util/platform.h>
#include <util/threading.h>

/* How long one step may take. */
#define STEP_TIMEOUT_MS 10000
/* Watchdog for the whole child. */
#define CHILD_TIMEOUT_MS 60000

enum result {
	RESULT_OK = 0,
	RESULT_SETUP_FAILED = 1,
	RESULT_SCRIPT_FAILED = 2,
	RESULT_DEADLOCK = 3,
	RESULT_WRONG_SCRIPT = 4,
	RESULT_NO_ERROR_LOGGED = 5,
	RESULT_NO_TICKS = 6,
	RESULT_CALL_FAILED = 7,
	RESULT_TICK_BEFORE_LOAD = 8,
};

/* ------------------------------------------------------------------------ */
/* What the scripts log. The callback runs on the thread that logs.         */

#define MAX_LINES 256

struct line {
	obs_script_t *script;
	char text[256];
};

static pthread_mutex_t lines_mutex = PTHREAD_MUTEX_INITIALIZER;
static struct line lines[MAX_LINES];
static size_t line_count;

/* Runs inside script_log(), so with the GIL held. */
static void (*on_line)(const char *text);

static void script_log(void *param, obs_script_t *script, int level, const char *msg)
{
	UNUSED_PARAMETER(param);

	pthread_mutex_lock(&lines_mutex);
	if (line_count < MAX_LINES) {
		lines[line_count].script = script;
		snprintf(lines[line_count].text, sizeof(lines[line_count].text), "%s", msg);
		line_count++;
	}
	pthread_mutex_unlock(&lines_mutex);

	if (level <= LOG_WARNING)
		fprintf(stderr, "script: %s\n", msg);
	if (on_line)
		on_line(msg);
}

/* The first line that contains both texts. */
static bool find_line(const char *text, const char *also, obs_script_t **script)
{
	bool found = false;

	pthread_mutex_lock(&lines_mutex);
	for (size_t i = 0; i < line_count && !found; i++) {
		if (strstr(lines[i].text, text) && strstr(lines[i].text, also)) {
			found = true;
			if (script)
				*script = lines[i].script;
		}
	}
	pthread_mutex_unlock(&lines_mutex);
	return found;
}

static bool wait_line(const char *text)
{
	for (int i = 0; i < STEP_TIMEOUT_MS / 10; i++) {
		if (find_line(text, "", NULL))
			return true;
		os_sleep_ms(10);
	}
	return false;
}

/* ------------------------------------------------------------------------ */

static bool start_core(bool video)
{
	if (!obs_startup("en-US", NULL, NULL))
		return false;
	if (video) {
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
		int ret = obs_reset_video(&ovi);
		if (ret != OBS_VIDEO_SUCCESS) {
			fprintf(stderr, "obs_reset_video failed: %d\n", ret);
			return false;
		}
	}
	obs_scripting_set_log_callback(script_log, NULL);
	return obs_scripting_load();
}

static void stop_core(void)
{
	obs_scripting_unload();
	obs_shutdown();
}

/* Scripts are Python modules, so each needs a name of its own. */
static obs_script_t *load_script(const char *name, const char *text)
{
	const char *tmp = getenv("TMPDIR");
	struct dstr path = {0};
	obs_script_t *script = NULL;

	dstr_printf(&path, "%s/test_python_script_context_%d_%s.py", tmp && *tmp ? tmp : "/tmp", (int)getpid(), name);
	if (os_quick_write_utf8_file(path.array, text, strlen(text), false))
		script = obs_script_create(path.array, NULL);
	os_unlink(path.array);
	dstr_free(&path);

	if (script && !obs_script_loaded(script)) {
		obs_script_destroy(script);
		script = NULL;
	}
	if (!script)
		fprintf(stderr, "the Python script '%s' did not load\n", name);
	return script;
}

/* A call into a script on a thread of its own. */
struct job {
	pthread_t thread;
	os_event_t *done;
	obs_script_t *script;
	const char *name;
	const char *text;
	/* For the unload cases: script_update() waits for its thread. */
	bool wait;
};

static void *update_thread(void *param)
{
	struct job *job = param;
	obs_data_t *settings = obs_data_create();
	obs_data_set_bool(settings, "run", true);
	obs_data_set_bool(settings, "wait", job->wait);
	obs_script_update(job->script, settings);
	obs_data_release(settings);
	os_event_signal(job->done);
	return NULL;
}

static void *load_thread(void *param)
{
	struct job *job = param;
	job->script = load_script(job->name, job->text);
	os_event_signal(job->done);
	return NULL;
}

static bool start_job(struct job *job, void *(*run)(void *))
{
	return os_event_init(&job->done, OS_EVENT_TYPE_MANUAL) == 0 &&
	       pthread_create(&job->thread, NULL, run, job) == 0;
}

static bool finish_job(struct job *job)
{
	if (os_event_timedwait(job->done, STEP_TIMEOUT_MS) != 0)
		return false;
	pthread_join(job->thread, NULL);
	os_event_destroy(job->done);
	return true;
}

/* ------------------------------------------------------------------------ */
/* Two scripts run at the same time.                                        */

static const char *first_text = "import sys, threading\n"
				"import obspython as obs\n"
				"\n"
				"sys.first_runs = threading.Event()\n"
				"sys.second_runs = threading.Event()\n"
				"sys.first_logged = threading.Event()\n"
				"sys.second_done = threading.Event()\n"
				"\n"
				"def tick(seconds):\n"
				"    pass\n"
				"\n"
				"def script_update(settings):\n"
				"    if not obs.obs_data_get_bool(settings, 'run'):\n"
				"        return\n"
				"    sys.first_runs.set()\n"
				"    sys.second_runs.wait(5)\n"
				"    obs.script_log(obs.LOG_INFO, 'first while second runs')\n"
				"    sys.first_logged.set()\n"
				"    sys.second_done.wait(5)\n"
				"    obs.script_log(obs.LOG_INFO, 'first after second')\n"
				"    obs.obs_add_tick_callback(tick)\n"
				"    obs.script_log(obs.LOG_INFO, 'first added its callback')\n";
static const char *second_text = "import sys\n"
				 "import obspython as obs\n"
				 "\n"
				 "def script_update(settings):\n"
				 "    if not obs.obs_data_get_bool(settings, 'run'):\n"
				 "        return\n"
				 "    sys.first_runs.wait(5)\n"
				 "    sys.second_runs.set()\n"
				 "    sys.first_logged.wait(5)\n"
				 "    obs.script_log(obs.LOG_INFO, 'the other script logs')\n";
/* Runs once the second script's call has returned to C. */
static const char *third_text = "import sys\n"
				"\n"
				"def script_update(settings):\n"
				"    sys.second_done.set()\n";

static enum result expect_script(const char *text, obs_script_t *expected)
{
	obs_script_t *script = NULL;
	if (!find_line(text, "", &script)) {
		fprintf(stderr, "'%s' was not logged\n", text);
		return RESULT_CALL_FAILED;
	}
	if (script != expected) {
		fprintf(stderr, "'%s' was logged for %s\n", text, script ? "another script" : "no script");
		return RESULT_WRONG_SCRIPT;
	}
	return RESULT_OK;
}

static enum result run_two_scripts(const char *unused)
{
	UNUSED_PARAMETER(unused);

	if (!start_core(false))
		return RESULT_SETUP_FAILED;
	struct job first = {.script = load_script("first", first_text)};
	struct job second = {.script = load_script("second", second_text)};
	if (!first.script || !second.script)
		return RESULT_SCRIPT_FAILED;

	if (!start_job(&first, update_thread) || !start_job(&second, update_thread))
		return RESULT_SETUP_FAILED;
	if (!finish_job(&second))
		return RESULT_DEADLOCK;
	/* Loading calls script_update(): the first script goes on. */
	obs_script_t *third = load_script("third", third_text);
	if (!third)
		return RESULT_SCRIPT_FAILED;
	if (!finish_job(&first))
		return RESULT_DEADLOCK;

	enum result r = expect_script("first while second runs", first.script);
	if (r == RESULT_OK)
		r = expect_script("the other script logs", second.script);
	if (r == RESULT_OK)
		r = expect_script("first after second", first.script);
	if (r == RESULT_OK)
		r = expect_script("first added its callback", first.script);
	if (r != RESULT_OK)
		return r;

	obs_script_destroy(third);
	obs_script_destroy(second.script);
	obs_script_destroy(first.script);
	stop_core();
	return RESULT_OK;
}

/* ------------------------------------------------------------------------ */
/* A script loads while another one is in script_tick().                    */

static const char *ticking_text = "import sys, threading, time\n"
				  "import obspython as obs\n"
				  "\n"
				  "sys.other_loads = threading.Event()\n"
				  "waited = False\n"
				  "\n"
				  "def script_tick(seconds):\n"
				  "    global waited\n"
				  "    if waited:\n"
				  "        return\n"
				  "    waited = True\n"
				  "    obs.script_log(obs.LOG_INFO, 'tick waits')\n"
				  "    sys.other_loads.wait(5)\n"
				  /* The other script gets on to the list of tick scripts. */
				  "    time.sleep(0.5)\n"
				  "    obs.script_log(obs.LOG_INFO, 'tick done')\n";
static const char *loading_text = "import sys, threading\n"
				  "import obspython as obs\n"
				  "\n"
				  "sys.other_loads.set()\n"
				  "ticked = threading.Event()\n"
				  "logged = False\n"
				  "\n"
				  "def script_load(settings):\n"
				  "    if ticked.wait(0.5):\n"
				  "        obs.script_log(obs.LOG_INFO, 'ticked before script_load() returned')\n"
				  "\n"
				  "def script_tick(seconds):\n"
				  "    global logged\n"
				  "    ticked.set()\n"
				  "    if not logged:\n"
				  "        logged = True\n"
				  "        obs.script_log(obs.LOG_INFO, 'the loaded script ticks')\n";

static enum result run_load_during_tick(const char *unused)
{
	UNUSED_PARAMETER(unused);

	if (!start_core(true))
		return RESULT_SETUP_FAILED;
	obs_script_t *ticking = load_script("ticking", ticking_text);
	if (!ticking)
		return RESULT_SCRIPT_FAILED;
	if (!wait_line("tick waits"))
		return RESULT_NO_TICKS;

	struct job job = {.name = "loading", .text = loading_text};
	if (!start_job(&job, load_thread))
		return RESULT_SETUP_FAILED;
	if (!finish_job(&job)) {
		fprintf(stderr, "the script did not load within %d ms while another one ticked\n", STEP_TIMEOUT_MS);
		return RESULT_DEADLOCK;
	}
	if (!job.script)
		return RESULT_SCRIPT_FAILED;
	if (!wait_line("tick done") || !wait_line("the loaded script ticks"))
		return RESULT_NO_TICKS;
	if (find_line("ticked before script_load() returned", "", NULL)) {
		fprintf(stderr, "script_tick() ran before script_load() returned\n");
		return RESULT_TICK_BEFORE_LOAD;
	}

	obs_script_destroy(job.script);
	obs_script_destroy(ticking);
	stop_core();
	return RESULT_OK;
}

/* ------------------------------------------------------------------------ */
/* Calls that need a script, made on a thread that the script started.      */

struct own_thread_call {
	const char *name;
	const char *call;
	bool frontend;
	/* OBS calls the callback by itself. */
	bool runs;
};

static const struct own_thread_call own_thread_calls[] = {
	{"timer_add", "obs.timer_add(callback, 1)", false, true},
	{"timer_remove", "obs.timer_remove(callback)", false, false},
	{"obs_add_tick_callback", "obs.obs_add_tick_callback(callback)", false, true},
	{"obs_remove_tick_callback", "obs.obs_remove_tick_callback(callback)", false, false},
	{"signal_handler_connect", "obs.signal_handler_connect(handler, 'source_create', callback)", false, false},
	{"signal_handler_disconnect", "obs.signal_handler_disconnect(handler, 'source_create', callback)", false,
	 false},
	{"signal_handler_connect_global", "obs.signal_handler_connect_global(handler, callback)", false, false},
	{"signal_handler_disconnect_global", "obs.signal_handler_disconnect_global(handler, callback)", false, false},
	{"obs_hotkey_register_frontend", "obs.obs_hotkey_register_frontend('name', 'text', callback)", false, false},
	{"obs_hotkey_unregister", "obs.obs_hotkey_unregister(callback)", false, false},
	{"obs_properties_add_button", "obs.obs_properties_add_button(props, 'name', 'text', callback)", false, false},
	{"obs_property_set_modified_callback", "obs.obs_property_set_modified_callback(prop, callback)", false, false},
	{"obs_frontend_add_save_callback", "obs.obs_frontend_add_save_callback(callback)", true, false},
	{"obs_frontend_remove_save_callback", "obs.obs_frontend_remove_save_callback(callback)", true, false},
	{"obs_frontend_add_event_callback", "obs.obs_frontend_add_event_callback(callback)", true, false},
	{"obs_frontend_remove_event_callback", "obs.obs_frontend_remove_event_callback(callback)", true, false},
};

enum own_thread_when {
	/* While script_update() waits for the thread and another script, called
	 * later, runs as well. */
	WHEN_UPDATE_WAITS,
	/* After script_update() returned: no script runs, or only the other. */
	WHEN_NO_SCRIPT_RUNS,
	WHEN_OTHER_SCRIPT_RUNS,
};

static enum own_thread_when when;

static const char *own_thread_text = "import sys, threading, time\n"
				     "import obspython as obs\n"
				     "\n"
				     "sys.other_runs = threading.Event()\n"
				     "sys.thread_done = threading.Event()\n"
				     "ran = False\n"
				     "\n"
				     "def callback(*args):\n"
				     "    global ran\n"
				     "    if not ran:\n"
				     "        ran = True\n"
				     "        obs.script_log(obs.LOG_INFO, 'the callback ran')\n"
				     "\n"
				     "handler = obs.obs_get_signal_handler()\n"
				     "props = obs.obs_properties_create()\n"
				     "prop = obs.obs_properties_add_bool(props, 'bool', 'text')\n"
				     "\n"
				     "def on_own_thread():\n"
				     "    try:\n"
				     "        %s\n"
				     "        %s\n"
				     "        obs.script_log(obs.LOG_INFO, 'the call returned')\n"
				     "    finally:\n"
				     "        sys.thread_done.set()\n"
				     "\n"
				     "def script_update(settings):\n"
				     "    if not hasattr(obs, '%s'):\n"
				     "        obs.script_log(obs.LOG_INFO, 'not in this build')\n"
				     "        return\n"
				     "    if not obs.obs_data_get_bool(settings, 'run'):\n"
				     "        return\n"
				     "    thread = threading.Thread(target=on_own_thread)\n"
				     "    thread.start()\n"
				     "    obs.script_log(obs.LOG_INFO, 'update waits')\n"
				     "    %s\n"
				     "    obs.script_log(obs.LOG_INFO, 'update done')\n"
				     "\n"
				     "def script_unload():\n"
				     "    obs.obs_properties_destroy(props)\n";
static const char *other_text = "import sys\n"
				"import obspython as obs\n"
				"\n"
				"def script_update(settings):\n"
				"    if obs.obs_data_get_bool(settings, 'run'):\n"
				"        sys.other_runs.set()\n"
				"        sys.thread_done.wait(5)\n";

static bool wait_result(void)
{
	for (int i = 0; i < STEP_TIMEOUT_MS / 10; i++) {
		if (find_line("the call returned", "", NULL) || find_line("RuntimeError", "", NULL))
			return true;
		os_sleep_ms(10);
	}
	return false;
}

/* The call failed with an error that names the function. */
static enum result expect_error(const char *name)
{
	if (wait_result() && !find_line("the call returned", "", NULL) && find_line("RuntimeError", name, NULL))
		return RESULT_OK;
	fprintf(stderr, "%s() on a thread of the script did not log an error that names it\n", name);
	return RESULT_NO_ERROR_LOGGED;
}

static enum result run_own_thread_call(const char *name)
{
	const struct own_thread_call *call = NULL;
	for (size_t i = 0; i < OBS_COUNTOF(own_thread_calls); i++) {
		if (strcmp(own_thread_calls[i].name, name) == 0)
			call = &own_thread_calls[i];
	}
	if (!call || !start_core(call->runs))
		return RESULT_SETUP_FAILED;

	/* An error is not caught: Python writes it to sys.stderr, which is the
	 * script log. */
	struct dstr text = {0};
	dstr_printf(&text, own_thread_text, when == WHEN_NO_SCRIPT_RUNS ? "time.sleep(0.5)" : "sys.other_runs.wait(5)",
		    call->call, call->name, when == WHEN_UPDATE_WAITS ? "thread.join()" : "pass");
	struct job own = {.script = load_script("own_thread", text.array)};
	dstr_free(&text);
	struct job other = {.script = load_script("other", other_text)};
	if (!own.script || !other.script)
		return RESULT_SCRIPT_FAILED;

	if (find_line("not in this build", "", NULL)) {
		if (!call->frontend) {
			fprintf(stderr, "obspython has no %s()\n", name);
			return RESULT_CALL_FAILED;
		}
	} else {
		if (!start_job(&own, update_thread) || !wait_line("update waits"))
			return RESULT_SCRIPT_FAILED;
		if (when != WHEN_UPDATE_WAITS && !finish_job(&own))
			return RESULT_DEADLOCK;
		if (when != WHEN_NO_SCRIPT_RUNS && (!start_job(&other, update_thread) || !finish_job(&other)))
			return RESULT_DEADLOCK;
		if (when == WHEN_UPDATE_WAITS && !finish_job(&own))
			return RESULT_DEADLOCK;

		enum result r = RESULT_OK;
		if (when != WHEN_UPDATE_WAITS)
			r = expect_error(name);
		else
			r = expect_script("the call returned", own.script);
		if (r == RESULT_OK && when == WHEN_UPDATE_WAITS && call->runs) {
			wait_line("the callback ran");
			r = expect_script("the callback ran", own.script);
		}
		/* The script itself goes on. */
		if (r == RESULT_OK)
			r = expect_script("update done", own.script);
		if (r != RESULT_OK)
			return r;
	}

	obs_script_destroy(other.script);
	obs_script_destroy(own.script);
	stop_core();
	return RESULT_OK;
}

/* A call into another script inside the script's own call, on one thread. */
static const char *nested_text = "import sys, threading\n"
				 "import obspython as obs\n"
				 "\n"
				 "sys.other_runs = threading.Event()\n"
				 "sys.thread_done = threading.Event()\n"
				 "sys.handler = obs.obs_get_signal_handler()\n"
				 "obs.signal_handler_add(sys.handler, 'void test_context()')\n"
				 "\n"
				 "def callback():\n"
				 "    obs.remove_current_callback()\n"
				 "    obs.script_log(obs.LOG_INFO, 'the callback ran')\n"
				 "\n"
				 "def on_own_thread():\n"
				 "    try:\n"
				 "        sys.other_runs.wait(5)\n"
				 "        obs.timer_add(callback, 1)\n"
				 "        obs.script_log(obs.LOG_INFO, 'the call returned')\n"
				 "    finally:\n"
				 "        sys.thread_done.set()\n"
				 "\n"
				 "def script_update(settings):\n"
				 "    if not obs.obs_data_get_bool(settings, 'run'):\n"
				 "        return\n"
				 "    thread = threading.Thread(target=on_own_thread)\n"
				 "    thread.start()\n"
				 "    data = obs.calldata_create()\n"
				 "    obs.signal_handler_signal(sys.handler, 'test_context', data)\n"
				 "    obs.calldata_destroy(data)\n"
				 "    thread.join()\n"
				 "    obs.script_log(obs.LOG_INFO, 'update done')\n";
static const char *nested_other_text = "import sys\n"
				       "import obspython as obs\n"
				       "\n"
				       "def on_signal(data):\n"
				       "    obs.script_log(obs.LOG_INFO, 'the other script is called')\n"
				       "    sys.other_runs.set()\n"
				       "    sys.thread_done.wait(5)\n"
				       "\n"
				       "obs.signal_handler_connect(sys.handler, 'test_context', on_signal)\n";

static enum result run_nested_call(const char *unused)
{
	UNUSED_PARAMETER(unused);

	if (!start_core(true))
		return RESULT_SETUP_FAILED;
	struct job own = {.script = load_script("nested", nested_text)};
	struct job other = {.script = load_script("nested_other", nested_other_text)};
	if (!own.script || !other.script)
		return RESULT_SCRIPT_FAILED;
	if (!start_job(&own, update_thread) || !finish_job(&own))
		return RESULT_DEADLOCK;

	enum result r = expect_script("the other script is called", other.script);
	if (r == RESULT_OK)
		r = expect_script("the call returned", own.script);
	if (r == RESULT_OK) {
		wait_line("the callback ran");
		r = expect_script("the callback ran", own.script);
	}
	if (r == RESULT_OK)
		r = expect_script("update done", own.script);
	if (r != RESULT_OK)
		return r;

	obs_script_destroy(other.script);
	obs_script_destroy(own.script);
	stop_core();
	return RESULT_OK;
}

/* Threads that start elsewhere than in script_update(), or call OBS through
 * another module. The script waits for each of them. */
static const char *places_text = "import sys, threading, types\n"
				 "import obspython as obs\n"
				 "\n"
				 "def on_thread(function, *args):\n"
				 "    def run():\n"
				 "        function(*args)\n"
				 "    thread = threading.Thread(target=run)\n"
				 "    thread.start()\n"
				 "    thread.join()\n"
				 "\n"
				 "def callback(*args):\n"
				 "    pass\n"
				 "\n"
				 "def add(where):\n"
				 "    obs.timer_add(callback, 1000)\n"
				 "    obs.script_log(obs.LOG_INFO, 'added ' + where)\n"
				 "\n"
				 "add_on_import = threading.Thread(target=lambda: add('at import'))\n"
				 "add_on_import.start()\n"
				 "add_on_import.join()\n"
				 "\n"
				 "helper = types.ModuleType('helper')\n"
				 "exec(\"def call(function, *args):\\n    function(*args)\\n\", helper.__dict__)\n"
				 "\n"
				 "runs = 0\n"
				 "\n"
				 "def once():\n"
				 "    global runs\n"
				 "    runs += 1\n"
				 "    obs.script_log(obs.LOG_INFO, 'callback run %d' % runs)\n"
				 "    on_thread(obs.remove_current_callback)\n"
				 "\n"
				 "def script_load(settings):\n"
				 "    on_thread(add, 'in script_load')\n"
				 "    on_thread(helper.call, obs.timer_add, callback, 1000)\n"
				 "    obs.script_log(obs.LOG_INFO, 'added from a helper module')\n"
				 "    obs.timer_add(once, 1)\n"
				 "\n"
				 "ticked = False\n"
				 "\n"
				 "def script_tick(seconds):\n"
				 "    global ticked\n"
				 "    if not ticked:\n"
				 "        ticked = True\n"
				 "        on_thread(add, 'in script_tick')\n";

static enum result run_places(const char *unused)
{
	UNUSED_PARAMETER(unused);

	if (!start_core(true))
		return RESULT_SETUP_FAILED;
	obs_script_t *script = load_script("places", places_text);
	if (!script)
		return RESULT_SCRIPT_FAILED;
	wait_line("added in script_tick");
	wait_line("callback run 1");
	os_sleep_ms(300);

	static const char *const logged[] = {"added at import", "added in script_load", "added from a helper module",
					     "added in script_tick", "callback run 1"};
	for (size_t i = 0; i < OBS_COUNTOF(logged); i++) {
		enum result r = expect_script(logged[i], script);
		if (r != RESULT_OK)
			return r;
	}
	if (find_line("RuntimeError", "", NULL))
		return RESULT_CALL_FAILED;
	if (find_line("callback run 2", "", NULL)) {
		fprintf(stderr, "remove_current_callback() on a thread did not remove the callback\n");
		return RESULT_CALL_FAILED;
	}

	obs_script_destroy(script);
	stop_core();
	return RESULT_OK;
}

/* The script is unloaded and freed while its thread still runs. */
static const char *unload_text = "import sys, threading\n"
				 "import obspython as obs\n"
				 "\n"
				 "sys.unloaded = threading.Event()\n"
				 "\n"
				 "def callback():\n"
				 "    pass\n"
				 "\n"
				 "def on_own_thread():\n"
				 "    obs.script_log(obs.LOG_INFO, 'thread waits')\n"
				 "    sys.unloaded.wait(5)\n"
				 "    obs.timer_add(callback, 1)\n"
				 "    obs.script_log(obs.LOG_INFO, 'the call returned')\n"
				 "\n"
				 "def script_update(settings):\n"
				 "    if obs.obs_data_get_bool(settings, 'run'):\n"
				 "        thread = threading.Thread(target=on_own_thread)\n"
				 "        thread.start()\n"
				 "        if obs.obs_data_get_bool(settings, 'wait'):\n"
				 "            thread.join()\n";
static const char *unloaded_text = "import sys\n"
				   "\n"
				   "sys.unloaded.set()\n";

static bool unload_during_update;

static enum result run_unload(const char *unused)
{
	UNUSED_PARAMETER(unused);

	if (!start_core(false))
		return RESULT_SETUP_FAILED;
	struct job own = {.script = load_script("unload", unload_text), .wait = unload_during_update};
	if (!own.script)
		return RESULT_SCRIPT_FAILED;
	if (!start_job(&own, update_thread) || !wait_line("thread waits"))
		return RESULT_SCRIPT_FAILED;
	if (!unload_during_update && !finish_job(&own))
		return RESULT_DEADLOCK;
	obs_script_destroy(own.script);

	obs_script_t *after = load_script("unloaded", unloaded_text);
	if (!after)
		return RESULT_SCRIPT_FAILED;
	enum result r = expect_error("timer_add");
	if (r != RESULT_OK)
		return r;
	if (unload_during_update && !finish_job(&own))
		return RESULT_DEADLOCK;

	obs_script_destroy(after);
	stop_core();
	return RESULT_OK;
}

/* The script is unloaded and freed while its function waits, and the function
 * then goes on, on the thread that OBS called it on. */
static const char *freed_text = "import sys, threading\n"
				"import obspython as obs\n"
				"\n"
				"sys.unloaded = threading.Event()\n"
				"sys.handler = obs.obs_get_signal_handler()\n"
				"\n"
				"def callback():\n"
				"    pass\n"
				"\n"
				"def wait():\n"
				"    obs.script_log(obs.LOG_INFO, 'waits')\n"
				"    sys.unloaded.wait(5)\n"
				"\n"
				"def signal():\n"
				"    data = obs.calldata_create()\n"
				"    obs.signal_handler_signal(sys.handler, 'test_context', data)\n"
				"    obs.calldata_destroy(data)\n"
				"\n"
				"def go_on():\n"
				"    obs.script_log(obs.LOG_INFO, 'goes on')\n"
				"    obs.timer_add(callback, 1)\n"
				"    obs.script_log(obs.LOG_INFO, 'the call returned')\n"
				"\n"
				"def on_signal(data):\n"
				"    %s\n"
				"\n"
				"obs.signal_handler_connect(sys.handler, 'test_context', on_signal)\n"
				"\n"
				"def script_update(settings):\n"
				"    if obs.obs_data_get_bool(settings, 'run'):\n"
				"        %s\n";
static const char *freed_other_text = "import sys, threading\n"
				      "import obspython as obs\n"
				      "\n"
				      "def on_signal(data):\n"
				      "    %s\n"
				      "\n"
				      "obs.signal_handler_connect(sys.handler, 'test_context', on_signal)\n"
				      "\n"
				      "def script_update(settings):\n"
				      "    if obs.obs_data_get_bool(settings, 'run'):\n"
				      "        data = obs.calldata_create()\n"
				      "        obs.signal_handler_signal(sys.handler, 'test_context', data)\n"
				      "        obs.calldata_destroy(data)\n"
				      "        obs.script_log(obs.LOG_INFO, 'the other script goes on')\n";

struct freed_case {
	const char *name;
	const char *on_signal;
	const char *on_update;
	const char *other_on_signal;
	/* The other script's call is the outer one. */
	bool other_calls;
};

static const struct freed_case freed_cases[] = {
	{"its own call", "pass", "wait(); go_on()", "pass", false},
	{"its call of another script", "pass", "signal(); go_on()",
	 "obs.script_log(obs.LOG_INFO, 'waits'); sys.unloaded.wait(5)", false},
	{"another script's call of it", "wait(); go_on()", "pass", "pass", true},
};

static obs_script_t *load_format(const char *name, const char *format, ...)
{
	struct dstr text = {0};
	va_list args;
	va_start(args, format);
	dstr_vprintf(&text, format, args);
	va_end(args);
	obs_script_t *script = load_script(name, text.array);
	dstr_free(&text);
	return script;
}

static enum result run_freed(const char *name)
{
	const struct freed_case *c = NULL;
	for (size_t i = 0; i < OBS_COUNTOF(freed_cases); i++) {
		if (strcmp(freed_cases[i].name, name) == 0)
			c = &freed_cases[i];
	}
	if (!c || !start_core(false))
		return RESULT_SETUP_FAILED;
	signal_handler_add(obs_get_signal_handler(), "void test_context()");

	struct job own = {.script = load_format("freed", freed_text, c->on_signal, c->on_update)};
	struct job other = {.script = load_format("freed_other", freed_other_text, c->other_on_signal)};
	if (!own.script || !other.script)
		return RESULT_SCRIPT_FAILED;
	struct job *call = c->other_calls ? &other : &own;
	if (!start_job(call, update_thread) || !wait_line("waits"))
		return RESULT_SCRIPT_FAILED;
	obs_script_destroy(own.script);

	/* Loading it lets the function go on. */
	obs_script_t *after = load_script("unloaded", unloaded_text);
	if (!after)
		return RESULT_SCRIPT_FAILED;
	if (!finish_job(call))
		return RESULT_DEADLOCK;

	/* The log must not get the freed script, nor the other one. */
	enum result r = expect_script("goes on", NULL);
	if (r == RESULT_OK)
		r = expect_error("timer_add");
	if (r == RESULT_OK && c->other_calls)
		r = expect_script("the other script goes on", other.script);
	if (r != RESULT_OK)
		return r;

	obs_script_destroy(after);
	obs_script_destroy(other.script);
	stop_core();
	return RESULT_OK;
}

/* A signal waits for the GIL to call a script that is freed meanwhile. */
static const char *removed_text = "import sys\n"
				  "import obspython as obs\n"
				  "\n"
				  /* No log: it is dropped while the other script logs. */
				  "def on_signal(data):\n"
				  "    sys.removed_ran = True\n"
				  "\n"
				  "handler = obs.obs_get_signal_handler()\n"
				  "obs.signal_handler_connect(handler, 'test_context', on_signal)\n";
static const char *remover_text = "import obspython as obs\n"
				  "\n"
				  "def script_update(settings):\n"
				  "    if obs.obs_data_get_bool(settings, 'run'):\n"
				  "        obs.script_log(obs.LOG_INFO, 'free the script now')\n";

static const char *report_text =
	"import sys\n"
	"import obspython as obs\n"
	"\n"
	"ran = hasattr(sys, 'removed_ran')\n"
	"obs.script_log(obs.LOG_INFO, 'the callback ran' if ran else 'the callback did not run')\n";

static struct job signal_job;

static void *signal_thread(void *param)
{
	struct job *job = param;
	calldata_t data = {0};
	signal_handler_signal(obs_get_signal_handler(), "test_context", &data);
	calldata_free(&data);
	os_event_signal(job->done);
	return NULL;
}

static void free_while_signal_waits(const char *text)
{
	if (strcmp(text, "free the script now") != 0)
		return;
	/* This thread has the GIL, so the signal's thread gets as far as waiting
	 * for it. Unloading may hand it over, but marks the callback as removed
	 * first. */
	if (!start_job(&signal_job, signal_thread))
		return;
	os_sleep_ms(500);
	obs_script_destroy(signal_job.script);
	signal_job.script = NULL;
}

static enum result run_removed_while_waiting(const char *unused)
{
	UNUSED_PARAMETER(unused);

	if (!start_core(false))
		return RESULT_SETUP_FAILED;
	signal_handler_add(obs_get_signal_handler(), "void test_context()");
	signal_job.script = load_script("removed", removed_text);
	struct job remover = {.script = load_script("remover", remover_text)};
	if (!signal_job.script || !remover.script)
		return RESULT_SCRIPT_FAILED;

	on_line = free_while_signal_waits;
	if (!start_job(&remover, update_thread) || !finish_job(&remover))
		return RESULT_DEADLOCK;
	on_line = NULL;
	if (signal_job.script)
		return RESULT_SETUP_FAILED;
	if (!finish_job(&signal_job))
		return RESULT_DEADLOCK;
	obs_script_t *report = load_script("report", report_text);
	if (!report)
		return RESULT_SCRIPT_FAILED;
	if (!find_line("the callback did not run", "", NULL)) {
		fprintf(stderr, "a callback of a freed script ran\n");
		return RESULT_CALL_FAILED;
	}

	obs_script_destroy(report);
	obs_script_destroy(remover.script);
	stop_core();
	return RESULT_OK;
}

/* Callbacks that the script adds in script_unload(), or before it fails to
 * load, must not outlive it. */
static const char *late_unload_text = "import obspython as obs\n"
				      "\n"
				      "def callback():\n"
				      "    obs.script_log(obs.LOG_INFO, 'the callback ran')\n"
				      "\n"
				      "def script_unload():\n"
				      "    obs.timer_add(callback, 100)\n"
				      "    obs.script_log(obs.LOG_INFO, 'added')\n";
static const char *late_failed_text = "import obspython as obs\n"
				      "\n"
				      "def callback():\n"
				      "    obs.script_log(obs.LOG_INFO, 'the callback ran')\n"
				      "\n"
				      "obs.timer_add(callback, 100)\n"
				      "obs.script_log(obs.LOG_INFO, 'added')\n"
				      "raise ValueError('this script fails to load')\n";

static enum result run_late_callback(const char *name)
{
	bool fails = strcmp(name, "failed load") == 0;

	if (!start_core(true))
		return RESULT_SETUP_FAILED;
	/* load_script() destroys a script that failed to load. */
	obs_script_t *script = load_script("late", fails ? late_failed_text : late_unload_text);
	if ((script == NULL) != fails)
		return RESULT_SCRIPT_FAILED;
	obs_script_destroy(script);
	if (!find_line("added", "", NULL))
		return RESULT_SCRIPT_FAILED;

	/* It may have run before the script was destroyed. */
	pthread_mutex_lock(&lines_mutex);
	line_count = 0;
	pthread_mutex_unlock(&lines_mutex);
	os_sleep_ms(1000);
	if (find_line("the callback ran", "", NULL)) {
		fprintf(stderr, "a callback of a freed script ran\n");
		return RESULT_CALL_FAILED;
	}
	stop_core();
	return RESULT_OK;
}

/* ------------------------------------------------------------------------ */
/* A script calls a function that waits, for a libobs lock or for the UI
 * thread, while the thread it waits for calls another script (#7946).      */

static int sources_alive;

static const char *test_source_name(void *type_data)
{
	UNUSED_PARAMETER(type_data);
	return "test";
}

static void *test_source_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	__atomic_add_fetch(&sources_alive, 1, __ATOMIC_SEQ_CST);
	return source;
}

static void test_source_destroy(void *data)
{
	UNUSED_PARAMETER(data);
	__atomic_sub_fetch(&sources_alive, 1, __ATOMIC_SEQ_CST);
}

static struct obs_source_info test_input = {
	.id = "test_input",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = test_source_name,
	.create = test_source_create,
	.destroy = test_source_destroy,
};
static struct obs_source_info test_filter = {
	.id = "test_filter",
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = test_source_name,
	.create = test_source_create,
	.destroy = test_source_destroy,
};

static struct job waiting_job;
static struct job reached_job;
static obs_scene_t *held_scene;
static obs_source_t *held_source;
static obs_sceneitem_t *held_group;

/* Runs where the waiting script's call cannot go on. */
static void call_other_script(void)
{
	static bool called;
	if (called)
		return;
	called = true;

	if (!start_job(&waiting_job, update_thread) || !wait_line("calls"))
		_exit(RESULT_SCRIPT_FAILED);
	os_sleep_ms(200); /* from the log line to the lock */
	if (find_line("the call returned", "", NULL)) {
		fprintf(stderr, "the call did not wait\n");
		_exit(RESULT_CALL_FAILED);
	}
	if (!start_job(&reached_job, update_thread) || !finish_job(&reached_job)) {
		fprintf(stderr, "no other script could run while the call waited\n");
		_exit(RESULT_DEADLOCK);
	}
}

static void in_enum_filters(obs_source_t *parent, obs_source_t *filter, void *param)
{
	UNUSED_PARAMETER(parent);
	UNUSED_PARAMETER(filter);
	UNUSED_PARAMETER(param);
	call_other_script();
}

static void hold_filters(void)
{
	obs_source_enum_filters(held_source, in_enum_filters, NULL);
}

static bool in_enum_items(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	UNUSED_PARAMETER(scene);
	UNUSED_PARAMETER(item);
	UNUSED_PARAMETER(param);
	call_other_script();
	return true;
}

static void hold_scene(void)
{
	obs_scene_enum_items(held_scene, in_enum_items, NULL);
}

static void hold_group(void)
{
	obs_sceneitem_group_enum_items(held_group, in_enum_items, NULL);
}

static void in_signal(void *param, calldata_t *data)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(data);
	call_other_script();
}

/* The last reference of a source removes its filters, which emits this. */
static void hold_filter_signal(void)
{
	calldata_t data = {0};
	signal_handler_connect(obs_get_signal_handler(), "source_filter_remove", in_signal, NULL);
	signal_handler_signal(obs_get_signal_handler(), "source_filter_remove", &data);
	signal_handler_disconnect(obs_get_signal_handler(), "source_filter_remove", in_signal, NULL);
	calldata_free(&data);
}

static void in_global_signal(void *param, const char *signal, calldata_t *data)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(data);
	if (strcmp(signal, "test_context") == 0)
		call_other_script();
}

static void emit(void)
{
	calldata_t data = {0};
	signal_handler_signal(obs_get_signal_handler(), "test_context", &data);
	calldata_free(&data);
}

static void hold_signal(void)
{
	signal_handler_connect(obs_get_signal_handler(), "test_context", in_signal, NULL);
	emit();
	signal_handler_disconnect(obs_get_signal_handler(), "test_context", in_signal, NULL);
}

static void hold_global_signals(void)
{
	signal_handler_connect_global(obs_get_signal_handler(), in_global_signal, NULL);
	emit();
	signal_handler_disconnect_global(obs_get_signal_handler(), in_global_signal, NULL);
}

static bool in_enum_hotkeys(void *param, obs_hotkey_id id, obs_hotkey_t *key)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(id);
	UNUSED_PARAMETER(key);
	call_other_script();
	return true;
}

static void on_hotkey(void *param, obs_hotkey_id id, obs_hotkey_t *key, bool pressed)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(id);
	UNUSED_PARAMETER(key);
	UNUSED_PARAMETER(pressed);
}

static void hold_hotkeys(void)
{
	obs_hotkey_register_frontend("held", "held", on_hotkey, NULL);
	obs_enum_hotkeys(in_enum_hotkeys, NULL);
}

#define REAL(name) ((__typeof__(&name))dlsym(RTLD_NEXT, #name))
#define INTERPOSED __attribute__((visibility("default")))

/* The frontend's functions, in place of the ones in libobs-frontend-api: they
 * wait like the ones that ask the UI thread. The scripting library finds these
 * first, because they are in the executable. */
static bool frontend_released;

static void wait_like_the_frontend(void)
{
	for (int i = 0; i < 3 * STEP_TIMEOUT_MS / 2 / 10; i++) {
		if (__atomic_load_n(&frontend_released, __ATOMIC_SEQ_CST))
			return;
		os_sleep_ms(10);
	}
}

static void hold_frontend(void)
{
	call_other_script();
	__atomic_store_n(&frontend_released, true, __ATOMIC_SEQ_CST);
}

struct obs_frontend_source_list;

#define FRONTEND_CALL(type, name, params, result)                       \
	__attribute__((visibility("default"))) type name params;        \
	__attribute__((visibility("default"))) type name params         \
	{                                                               \
		wait_like_the_frontend();                               \
		result;                                                 \
	}

FRONTEND_CALL(char **, obs_frontend_get_scene_names, (void), return NULL)
FRONTEND_CALL(char **, obs_frontend_get_scene_collections, (void), return NULL)
FRONTEND_CALL(char **, obs_frontend_get_profiles, (void), return NULL)
FRONTEND_CALL(char *, obs_frontend_get_current_scene_collection, (void), return bstrdup("name"))
FRONTEND_CALL(char *, obs_frontend_get_current_profile, (void), return bstrdup("name"))
FRONTEND_CALL(void, obs_frontend_get_scenes, (struct obs_frontend_source_list * list), (void)list)
FRONTEND_CALL(void, obs_frontend_get_transitions, (struct obs_frontend_source_list * list), (void)list)
FRONTEND_CALL(obs_source_t *, obs_frontend_get_current_scene, (void), return obs_get_source_by_name("held source"))
FRONTEND_CALL(obs_source_t *, obs_frontend_get_current_transition, (void), return obs_get_source_by_name("held source"))
FRONTEND_CALL(int, obs_frontend_get_transition_duration, (void), return 300)
FRONTEND_CALL(void, obs_frontend_set_current_scene, (obs_source_t * source), (void)source)
FRONTEND_CALL(void, obs_frontend_set_current_transition, (obs_source_t * source), (void)source)
FRONTEND_CALL(void, obs_frontend_set_transition_duration, (int duration), (void)duration)
FRONTEND_CALL(void, obs_frontend_set_current_scene_collection, (const char *name), (void)name)
FRONTEND_CALL(void, obs_frontend_set_current_profile, (const char *name), (void)name)

/* obs_enum_sources() calls back without a lock since #8197, so nothing outside
 * libobs can hold it up. But it still takes the lock of the list, and releases
 * references. */
static bool enum_sources_waits;

INTERPOSED void obs_enum_sources(bool (*enum_proc)(void *, obs_source_t *), void *param)
{
	if (enum_sources_waits)
		wait_like_the_frontend();
	REAL(obs_enum_sources)(enum_proc, param);
}

static void hold_enum_sources(void)
{
	enum_sources_waits = true;
	hold_frontend();
}

struct waiting_call {
	const char *name;
	/* Runs when the script is loaded. */
	const char *setup;
	const char *call;
	const char *result;
	/* Gives back what the call returned. */
	const char *release;
	void (*hold)(void);
};

#define NEW_SOURCE                                                          \
	"source = obs.obs_source_create('test_input', 'released', None, None); "   \
	"filter = obs.obs_source_create('test_filter', 'of released', None, None); " \
	"obs.obs_source_filter_add(source, filter); obs.obs_source_release(filter)"

static const struct waiting_call waiting_calls[] = {
	{"obs_enum_sources", "pass", "keep(obs.obs_enum_sources())", "2", "obs.source_list_release(kept)",
	 hold_enum_sources},
	{"obs_source_enum_filters", "pass", "keep(obs.obs_source_enum_filters(held_source))", "1",
	 "obs.source_list_release(kept)", hold_filters},
	{"obs_scene_enum_items", "pass", "keep(obs.obs_scene_enum_items(held_scene))", "2",
	 "obs.sceneitem_list_release(kept)", hold_scene},
	{"obs_sceneitem_group_enum_items", "group = obs.obs_scene_get_group(held_scene, 'held group')",
	 "keep(obs.obs_sceneitem_group_enum_items(group))", "1", "obs.sceneitem_list_release(kept)", hold_group},
	{"signal_handler_connect", "pass", "obs.signal_handler_connect(handler, 'test_context', callback)", "None",
	 "pass", hold_signal},
	{"signal_handler_connect_global", "pass", "obs.signal_handler_connect_global(handler, callback)", "None",
	 "pass", hold_global_signals},
	{"obs_hotkey_register_frontend", "pass", "obs.obs_hotkey_register_frontend('name', 'text', callback) >= 0",
	 "True", "pass", hold_hotkeys},
	{"source_list_release", NEW_SOURCE, "obs.source_list_release([source])", "None", "pass", hold_filter_signal},
	{"sceneitem_list_release",
	 NEW_SOURCE "; item = obs.obs_scene_add(held_scene, source); obs.obs_sceneitem_addref(item); "
		    "obs.obs_sceneitem_remove(item); obs.obs_source_release(source)",
	 "obs.sceneitem_list_release([item])", "None", "pass", hold_filter_signal},

	{"obs_frontend_get_scene_names", "pass", "obs.obs_frontend_get_scene_names()", "0", "pass", hold_frontend},
	{"obs_frontend_get_scene_collections", "pass", "obs.obs_frontend_get_scene_collections()", "0", "pass",
	 hold_frontend},
	{"obs_frontend_get_profiles", "pass", "obs.obs_frontend_get_profiles()", "0", "pass", hold_frontend},
	{"obs_frontend_get_current_scene_collection", "pass", "obs.obs_frontend_get_current_scene_collection()", "name",
	 "pass", hold_frontend},
	{"obs_frontend_get_current_profile", "pass", "obs.obs_frontend_get_current_profile()", "name", "pass",
	 hold_frontend},
	{"obs_frontend_get_scenes", "pass", "obs.obs_frontend_get_scenes()", "0", "pass", hold_frontend},
	{"obs_frontend_get_transitions", "pass", "obs.obs_frontend_get_transitions()", "0", "pass", hold_frontend},
	{"obs_frontend_get_current_scene", "pass", "len(keep([obs.obs_frontend_get_current_scene()]))", "1",
	 "obs.source_list_release(kept)", hold_frontend},
	{"obs_frontend_get_current_transition", "pass", "len(keep([obs.obs_frontend_get_current_transition()]))", "1",
	 "obs.source_list_release(kept)", hold_frontend},
	{"obs_frontend_get_transition_duration", "pass", "obs.obs_frontend_get_transition_duration()", "300", "pass",
	 hold_frontend},
	{"obs_frontend_set_current_scene", "pass", "obs.obs_frontend_set_current_scene(held_source)", "None", "pass",
	 hold_frontend},
	{"obs_frontend_set_current_transition", "pass", "obs.obs_frontend_set_current_transition(held_source)", "None",
	 "pass", hold_frontend},
	{"obs_frontend_set_transition_duration", "pass", "obs.obs_frontend_set_transition_duration(1)", "None", "pass",
	 hold_frontend},
	{"obs_frontend_set_current_scene_collection", "pass", "obs.obs_frontend_set_current_scene_collection('name')",
	 "None", "pass", hold_frontend},
	{"obs_frontend_set_current_profile", "pass", "obs.obs_frontend_set_current_profile('name')", "None", "pass",
	 hold_frontend},
};

static const char *waiting_text = "import obspython as obs\n"
				  "\n"
				  "handler = obs.obs_get_signal_handler()\n"
				  "held_source = obs.obs_get_source_by_name('held source')\n"
				  "scene_source = obs.obs_get_source_by_name('held scene')\n"
				  "held_scene = obs.obs_scene_from_source(scene_source)\n"
				  "kept = []\n"
				  "\n"
				  "def keep(objects):\n"
				  "    kept.extend(objects)\n"
				  "    return objects\n"
				  "\n"
				  "def callback(*args):\n"
				  "    pass\n"
				  "\n"
				  "if hasattr(obs, '%s'):\n"
				  "    %s\n"
				  "else:\n"
				  "    obs.script_log(obs.LOG_INFO, 'not in this build')\n"
				  "\n"
				  "def script_update(settings):\n"
				  "    if not obs.obs_data_get_bool(settings, 'run'):\n"
				  "        return\n"
				  "    obs.script_log(obs.LOG_INFO, 'calls')\n"
				  "    result = %s\n"
				  "    if isinstance(result, list):\n"
				  "        result = len(result)\n"
				  "    obs.script_log(obs.LOG_INFO, 'the call returned %%s.' %% result)\n"
				  "    %s\n"
				  "    obs.obs_source_release(scene_source)\n"
				  "    obs.obs_source_release(held_source)\n"
				  "    obs.script_log(obs.LOG_INFO, 'released')\n";
static const char *reached_text = "def script_update(settings):\n"
				  "    pass\n";

static enum result run_waiting_call(const char *name)
{
	const struct waiting_call *call = NULL;
	for (size_t i = 0; i < OBS_COUNTOF(waiting_calls); i++) {
		if (strcmp(waiting_calls[i].name, name) == 0)
			call = &waiting_calls[i];
	}
	if (!call || !start_core(true))
		return RESULT_SETUP_FAILED;
	signal_handler_add(obs_get_signal_handler(), "void test_context()");
	obs_register_source(&test_input);
	obs_register_source(&test_filter);

	held_source = obs_source_create("test_input", "held source", NULL, NULL);
	obs_source_t *filter = obs_source_create("test_filter", "filter", NULL, NULL);
	obs_source_filter_add(held_source, filter);
	obs_source_release(filter);
	held_scene = obs_scene_create("held scene");
	obs_scene_add(held_scene, held_source);
	held_group = obs_scene_add_group(held_scene, "held group");
	obs_scene_add(obs_sceneitem_group_get_scene(held_group), held_source);

	waiting_job.script = load_format("waiting", waiting_text, name, call->setup, call->call, call->release);
	reached_job.script = load_script("reached", reached_text);
	if (!waiting_job.script || !reached_job.script)
		return RESULT_SCRIPT_FAILED;

	if (find_line("not in this build", "", NULL)) {
		if (call->hold != hold_frontend) {
			fprintf(stderr, "obspython has no %s()\n", name);
			return RESULT_CALL_FAILED;
		}
		return RESULT_OK;
	}

	call->hold();
	if (!waiting_job.done) {
		fprintf(stderr, "libobs did not call back, so nothing was held\n");
		return RESULT_SETUP_FAILED;
	}
	if (!finish_job(&waiting_job))
		return RESULT_DEADLOCK;
	struct dstr returned = {0};
	dstr_printf(&returned, "the call returned %s.", call->result);
	enum result r = expect_script(returned.array, waiting_job.script);
	dstr_free(&returned);
	if (r == RESULT_OK)
		r = expect_script("released", waiting_job.script);
	if (r != RESULT_OK)
		return r;

	obs_script_destroy(waiting_job.script);
	obs_script_destroy(reached_job.script);
	obs_scene_release(held_scene);
	obs_source_release(held_source);
	stop_core();
	if (sources_alive != 0) {
		fprintf(stderr, "%d sources were not destroyed: a reference is missing or left over\n", sources_alive);
		return RESULT_CALL_FAILED;
	}
	return RESULT_OK;
}

/* ------------------------------------------------------------------------ */
/* The functions of libobs and Python that the next cases watch, hold up or
 * make fail, in place of the real ones for the scripting library, as above.
 * Without a case that asks for it they only pass the call on. */

/* The call to hold up after libobs has done it, while the script has not yet
 * got it back. */
static const char *held_call;
static os_event_t *call_held;
static os_event_t *call_goes_on;
static void *held_callback;
static obs_hotkey_id held_id = OBS_INVALID_HOTKEY_ID;
static bool registration_fails;
/* How often the held call was undone: disconnected or unregistered. */
static volatile long undone;

static void hold_call(const char *name, void *callback)
{
	held_call = NULL;
	held_callback = callback;
	fprintf(stderr, "holding %s()\n", name);
	os_event_signal(call_held);
	os_event_wait(call_goes_on);
}

static bool is_held_call(const char *name)
{
	return held_call && strcmp(held_call, name) == 0;
}

INTERPOSED void signal_handler_connect_ref(signal_handler_t *handler, const char *signal, signal_callback_t callback,
					   void *data)
{
	REAL(signal_handler_connect_ref)(handler, signal, callback, data);
	if (is_held_call("signal_handler_connect"))
		hold_call("signal_handler_connect", data);
}

INTERPOSED void signal_handler_connect_global(signal_handler_t *handler, global_signal_callback_t callback, void *data)
{
	REAL(signal_handler_connect_global)(handler, callback, data);
	if (is_held_call("signal_handler_connect_global"))
		hold_call("signal_handler_connect_global", data);
}

INTERPOSED void signal_handler_disconnect(signal_handler_t *handler, const char *signal, signal_callback_t callback,
					  void *data)
{
	if (data && data == held_callback)
		os_atomic_inc_long(&undone);
	REAL(signal_handler_disconnect)(handler, signal, callback, data);
}

INTERPOSED void signal_handler_disconnect_global(signal_handler_t *handler, global_signal_callback_t callback,
						 void *data)
{
	if (data && data == held_callback)
		os_atomic_inc_long(&undone);
	REAL(signal_handler_disconnect_global)(handler, callback, data);
}

INTERPOSED obs_hotkey_id obs_hotkey_register_frontend(const char *name, const char *description, obs_hotkey_func func,
						      void *data)
{
	if (!is_held_call("obs_hotkey_register_frontend"))
		return REAL(obs_hotkey_register_frontend)(name, description, func, data);

	if (!registration_fails)
		held_id = REAL(obs_hotkey_register_frontend)(name, description, func, data);
	hold_call("obs_hotkey_register_frontend", data);
	return held_id;
}

INTERPOSED void obs_hotkey_unregister(obs_hotkey_id id)
{
	/* With a failed registration no id is right. */
	if (held_callback && (registration_fails || id == held_id))
		os_atomic_inc_long(&undone);
	REAL(obs_hotkey_unregister)(id);
}

/* The references that the scripting library takes and gives back on the thread
 * of the script, while `counting`. */
#define MAX_REFS 16
static bool counting;
static pthread_t counting_thread;
static int appends;
static struct {
	void *object;
	int taken;
	int released;
} refs[MAX_REFS];
static size_t ref_count;

/* Python.h is not a dependency of the tests. */
INTERPOSED int PyList_Append(void *list, void *item);

static bool counts(void *caller)
{
	Dl_info info;
	return counting && pthread_equal(counting_thread, pthread_self()) && dladdr(caller, &info) && info.dli_fname &&
	       strstr(info.dli_fname, "obs-scripting");
}

static void count_ref(void *object, int taken, int released)
{
	size_t i = 0;
	while (i < ref_count && refs[i].object != object)
		i++;
	if (i == MAX_REFS)
		return;
	if (i == ref_count)
		refs[ref_count++].object = object;
	refs[i].taken += taken;
	refs[i].released += released;
}

INTERPOSED int PyList_Append(void *list, void *item)
{
	if (counts(__builtin_return_address(0)) && ++appends == 2) {
		void **error = dlsym(RTLD_DEFAULT, "PyExc_RuntimeError");
		void (*set_error)(void *, const char *) =
			(void (*)(void *, const char *))dlsym(RTLD_DEFAULT, "PyErr_SetString");
		set_error(*error, "the second append fails");
		return -1;
	}
	return ((int (*)(void *, void *))dlsym(RTLD_NEXT, "PyList_Append"))(list, item);
}

INTERPOSED obs_source_t *obs_source_get_ref(obs_source_t *source)
{
	obs_source_t *ref = REAL(obs_source_get_ref)(source);
	if (ref && counts(__builtin_return_address(0)))
		count_ref(ref, 1, 0);
	return ref;
}

INTERPOSED void obs_sceneitem_addref(obs_sceneitem_t *item)
{
	if (counts(__builtin_return_address(0)))
		count_ref(item, 1, 0);
	REAL(obs_sceneitem_addref)(item);
}

/* libobs can return straight to the scripting library from a release of its own,
 * at the end of the enumeration. So these count once the list is being built.
 *
 * The last reference destroys an object, which can call a script. */
static bool counts_release(void *caller)
{
	return appends > 0 && counts(caller);
}

INTERPOSED void obs_source_release(obs_source_t *source)
{
	if (counts_release(__builtin_return_address(0))) {
		count_ref(source, 0, 1);
		emit();
	}
	REAL(obs_source_release)(source);
}

INTERPOSED void obs_sceneitem_release(obs_sceneitem_t *item)
{
	if (counts_release(__builtin_return_address(0))) {
		count_ref(item, 0, 1);
		emit();
	}
	REAL(obs_sceneitem_release)(item);
}

/* ------------------------------------------------------------------------ */
/* An enumeration has collected its objects, but cannot build the list.       */

static const char *failing_calls[] = {
	"obs.obs_enum_sources()",
	"obs.obs_source_enum_filters(held_source)",
	"obs.obs_scene_enum_items(held_scene)",
	"obs.obs_sceneitem_group_enum_items(group)",
};

static const char *failing_text = "import obspython as obs\n"
				  "\n"
				  "def script_update(settings):\n"
				  "    if not obs.obs_data_get_bool(settings, 'run'):\n"
				  "        return\n"
				  "    held_source = obs.obs_get_source_by_name('held source')\n"
				  "    scene_source = obs.obs_get_source_by_name('held scene')\n"
				  "    held_scene = obs.obs_scene_from_source(scene_source)\n"
				  "    group = obs.obs_scene_get_group(held_scene, 'held group')\n"
				  "    obs.script_log(obs.LOG_INFO, 'counting starts')\n"
				  "    try:\n"
				  "        %s\n"
				  "        text = 'no error'\n"
				  "    except Exception as error:\n"
				  "        text = '%%s: %%s' %% (type(error).__name__, error)\n"
				  "    obs.script_log(obs.LOG_INFO, 'the call gave ' + text)\n"
				  "    obs.obs_source_release(scene_source)\n"
				  "    obs.obs_source_release(held_source)\n";
/* Called while the references are given back. */
static const char *raising_text =
	"import obspython as obs\n"
	"\n"
	"def callback(data):\n"
	"    obs.script_log(obs.LOG_INFO, 'the callback raises')\n"
	"    raise ValueError('from the callback')\n"
	"\n"
	"def script_load(settings):\n"
	"    obs.signal_handler_connect(obs.obs_get_signal_handler(), 'test_context', callback)\n";

static void count_during_call(const char *text)
{
	if (strcmp(text, "counting starts") == 0) {
		counting_thread = pthread_self();
		counting = true;
	} else if (strncmp(text, "the call gave", 13) == 0) {
		counting = false;
	}
}

static enum result run_failing_list(const char *call)
{
	if (!start_core(true))
		return RESULT_SETUP_FAILED;
	signal_handler_add(obs_get_signal_handler(), "void test_context()");
	obs_register_source(&test_input);
	obs_register_source(&test_filter);

	/* Two of each, so that there is a second append. */
	obs_source_t *source = obs_source_create("test_input", "held source", NULL, NULL);
	obs_source_t *other = obs_source_create("test_input", "other source", NULL, NULL);
	obs_scene_t *scene = obs_scene_create("held scene");
	obs_sceneitem_t *group = obs_scene_add_group(scene, "held group");
	obs_source_t *sources[] = {source, other};
	for (size_t i = 0; i < OBS_COUNTOF(sources); i++) {
		obs_source_t *filter = obs_source_create("test_filter", i ? "filter 2" : "filter 1", NULL, NULL);
		obs_source_filter_add(source, filter);
		obs_source_release(filter);
		obs_scene_add(scene, sources[i]);
		obs_scene_add(obs_sceneitem_group_get_scene(group), sources[i]);
	}

	struct job raising = {.script = load_script("raising", raising_text)};
	struct job failing = {.script = load_format("failing", failing_text, call)};
	if (!raising.script || !failing.script)
		return RESULT_SCRIPT_FAILED;

	on_line = count_during_call;
	if (!start_job(&failing, update_thread))
		return RESULT_SETUP_FAILED;
	if (!finish_job(&failing))
		return RESULT_DEADLOCK;
	on_line = NULL;

	enum result r = expect_script("the call gave RuntimeError: the second append fails", failing.script);
	if (r == RESULT_OK)
		r = expect_script("the callback raises", raising.script);
	if (r != RESULT_OK)
		return r;
	if (ref_count < 2) {
		fprintf(stderr, "only %zu objects were enumerated\n", ref_count);
		return RESULT_CALL_FAILED;
	}
	for (size_t i = 0; i < ref_count; i++) {
		if (refs[i].taken != 1 || refs[i].released != 1) {
			fprintf(stderr, "object %zu: %d references taken, %d given back\n", i, refs[i].taken,
				refs[i].released);
			return RESULT_CALL_FAILED;
		}
	}

	obs_script_destroy(failing.script);
	obs_script_destroy(raising.script);
	obs_scene_release(scene);
	obs_source_release(other);
	obs_source_release(source);
	stop_core();
	if (sources_alive != 0) {
		fprintf(stderr, "%d sources were not destroyed\n", sources_alive);
		return RESULT_CALL_FAILED;
	}
	return RESULT_OK;
}

/* ------------------------------------------------------------------------ */
/* The script is unloaded while it hands a callback to libobs: libobs has the
 * callback, but the script's call is not back.                             */

enum interruption {
	/* The whole unload runs meanwhile. */
	UNLOAD_DURING_CALL,
	/* The unload has marked the callback, then waits for another script's
	 * tick, and the call comes back in between. */
	UNLOAD_AROUND_CALL,
	/* Scripting itself is unloaded, and the call never comes back. */
	SCRIPTING_UNLOAD_DURING_CALL,
};

struct interrupted_case {
	const char *name;
	const char *function;
	const char *args;
	enum interruption interruption;
	bool fails;
};

#define SIGNAL_CASE "signal_handler_connect", "handler, 'test_context', callback"
#define GLOBAL_CASE "signal_handler_connect_global", "handler, callback"
#define HOTKEY_CASE "obs_hotkey_register_frontend", "'name', 'text', callback"

static const struct interrupted_case interrupted_cases[] = {
	{"signal, unload during the call", SIGNAL_CASE, UNLOAD_DURING_CALL, false},
	{"signal, unload around the call", SIGNAL_CASE, UNLOAD_AROUND_CALL, false},
	{"signal, scripting unload during the call", SIGNAL_CASE, SCRIPTING_UNLOAD_DURING_CALL, false},
	{"global signal, unload during the call", GLOBAL_CASE, UNLOAD_DURING_CALL, false},
	{"global signal, unload around the call", GLOBAL_CASE, UNLOAD_AROUND_CALL, false},
	{"global signal, scripting unload during the call", GLOBAL_CASE, SCRIPTING_UNLOAD_DURING_CALL, false},
	{"hotkey, unload during the call", HOTKEY_CASE, UNLOAD_DURING_CALL, false},
	{"hotkey, unload around the call", HOTKEY_CASE, UNLOAD_AROUND_CALL, false},
	{"hotkey, scripting unload during the call", HOTKEY_CASE, SCRIPTING_UNLOAD_DURING_CALL, false},
	{"failed hotkey, unload during the call", HOTKEY_CASE, UNLOAD_DURING_CALL, true},
	{"failed hotkey, unload around the call", HOTKEY_CASE, UNLOAD_AROUND_CALL, true},
};

static const char *interrupted_text = "import obspython as obs\n"
				      "\n"
				      "handler = obs.obs_get_signal_handler()\n"
				      "\n"
				      "def callback(*args):\n"
				      "    obs.script_log(obs.LOG_INFO, 'the callback runs')\n"
				      "\n"
				      "def marker(data):\n"
				      "    obs.script_log(obs.LOG_INFO, 'the marker runs')\n"
				      "\n"
				      "def script_load(settings):\n"
				      "    obs.signal_handler_connect(handler, 'test_marker', marker)\n"
				      "\n"
				      "def script_tick(seconds):\n"
				      "    pass\n"
				      "\n"
				      "def script_update(settings):\n"
				      "    if obs.obs_data_get_bool(settings, 'run'):\n"
				      "        obs.%s(%s)\n";
/* Its tick keeps the unload of the other script waiting. */
static const char *blocking_text = "import sys, threading\n"
				   "import obspython as obs\n"
				   "\n"
				   "sys.tick_goes_on = threading.Event()\n"
				   "\n"
				   "def script_tick(seconds):\n"
				   "    obs.script_log(obs.LOG_INFO, 'the tick waits')\n"
				   "    sys.tick_goes_on.wait(30)\n";
static const char *unblocking_text = "import sys\n"
				     "\n"
				     "sys.tick_goes_on.set()\n";

static void *destroy_thread(void *param)
{
	struct job *job = param;
	obs_script_destroy(job->script);
	os_event_signal(job->done);
	return NULL;
}

static size_t count_lines(const char *text)
{
	size_t count = 0;
	pthread_mutex_lock(&lines_mutex);
	for (size_t i = 0; i < line_count; i++)
		count += strstr(lines[i].text, text) != NULL;
	pthread_mutex_unlock(&lines_mutex);
	return count;
}

/* What a deferred call does is done once the ones before this one are. */
static bool wait_deferred_calls(void)
{
	static int runs;
	char name[32];
	snprintf(name, sizeof(name), "reloaded%d", runs++);

	obs_script_t *script = load_script(name, "pass\n");
	if (!script)
		return false;
	/* A reload waits for the deferred calls. It does not find its file again,
	 * which is logged and does not matter. */
	obs_script_reload(script);
	obs_script_destroy(script);
	return true;
}

static void emit_marker(void)
{
	calldata_t data = {0};
	signal_handler_signal(obs_get_signal_handler(), "test_marker", &data);
	calldata_free(&data);
}

/* Makes libobs call the callback that the script handed over. */
static void use_callback(void)
{
	emit();
	if (held_id != OBS_INVALID_HOTKEY_ID)
		obs_hotkey_trigger_routed_callback(held_id, true);
}

static void *use_thread(void *param)
{
	struct job *job = param;
	emit_marker();
	use_callback();
	os_event_signal(job->done);
	return NULL;
}

/* Until the unload has marked the callbacks, the marker logs. */
static bool wait_marked(void)
{
	for (int i = 0; i < STEP_TIMEOUT_MS / 10; i++) {
		size_t before = count_lines("the marker runs");
		emit_marker();
		if (count_lines("the marker runs") == before)
			return true;
		os_sleep_ms(10);
	}
	return false;
}

static log_handler_t last_log_handler;
static int freed_callbacks = -1;

static void count_freed_callbacks(int level, const char *format, va_list args, void *param)
{
	static const char text[] = "[Scripting] Total detached callbacks: ";
	char line[256];
	va_list copy;
	va_copy(copy, args);
	vsnprintf(line, sizeof(line), format, copy);
	va_end(copy);
	if (strncmp(line, text, sizeof(text) - 1) == 0)
		freed_callbacks = atoi(line + sizeof(text) - 1);
	last_log_handler(level, format, args, param);
}

/* libobs still calls the callback, so it must not be freed. */
static enum result expect_kept_callback(void)
{
	void *param;
	base_get_log_handler(&last_log_handler, &param);
	base_set_log_handler(count_freed_callbacks, param);

	obs_scripting_unload();
	use_callback();

	/* Only the marker's. */
	if (freed_callbacks != 1) {
		fprintf(stderr, "%d callbacks were freed, not 1\n", freed_callbacks);
		return RESULT_CALL_FAILED;
	}
	return RESULT_OK;
}

static enum result run_interrupted_call(const char *name)
{
	const struct interrupted_case *c = NULL;
	for (size_t i = 0; i < OBS_COUNTOF(interrupted_cases); i++) {
		if (strcmp(interrupted_cases[i].name, name) == 0)
			c = &interrupted_cases[i];
	}
	bool around = c && c->interruption == UNLOAD_AROUND_CALL;
	if (!c || !start_core(around) || os_event_init(&call_held, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&call_goes_on, OS_EVENT_TYPE_MANUAL) != 0)
		return RESULT_SETUP_FAILED;
	signal_handler_add(obs_get_signal_handler(), "void test_context()");
	signal_handler_add(obs_get_signal_handler(), "void test_marker()");
	obs_hotkey_enable_callback_rerouting(true);

	struct job call = {.script = load_format("interrupted", interrupted_text, c->function, c->args)};
	if (!call.script)
		return RESULT_SCRIPT_FAILED;
	registration_fails = c->fails;
	held_call = c->function;
	if (!start_job(&call, update_thread))
		return RESULT_SETUP_FAILED;
	if (os_event_timedwait(call_held, STEP_TIMEOUT_MS) != 0)
		return RESULT_CALL_FAILED;

	/* libobs has the callback and calls it. That needs the GIL, which the
	 * script's call must not keep. */
	struct job use = {0};
	if (!start_job(&use, use_thread))
		return RESULT_SETUP_FAILED;
	if (!finish_job(&use))
		return RESULT_DEADLOCK;
	if (!c->fails && !wait_line("the callback runs"))
		return RESULT_CALL_FAILED;

	obs_script_t *blocking = NULL;
	struct job unload = {.script = call.script};
	if (around) {
		blocking = load_script("blocking", blocking_text);
		if (!blocking)
			return RESULT_SCRIPT_FAILED;
		if (!wait_line("the tick waits"))
			return RESULT_NO_TICKS;
	}
	if (!start_job(&unload, destroy_thread))
		return RESULT_SETUP_FAILED;
	if (around ? !wait_marked() : !finish_job(&unload))
		return RESULT_DEADLOCK;

	size_t runs = count_lines("the callback runs");
	use_callback();
	if (c->interruption == SCRIPTING_UNLOAD_DURING_CALL)
		return expect_kept_callback();

	os_event_signal(call_goes_on);
	if (!finish_job(&call))
		return RESULT_DEADLOCK;
	if (around) {
		obs_script_t *unblocking = load_script("unblocking", unblocking_text);
		if (!unblocking)
			return RESULT_SCRIPT_FAILED;
		if (!finish_job(&unload))
			return RESULT_DEADLOCK;
		obs_script_destroy(unblocking);
		obs_script_destroy(blocking);
	}
	if (!wait_deferred_calls())
		return RESULT_SCRIPT_FAILED;

	long expected = c->fails ? 0 : 1;
	if (os_atomic_load_long(&undone) != expected) {
		fprintf(stderr, "undone %ld times, not %ld\n", os_atomic_load_long(&undone), expected);
		return RESULT_CALL_FAILED;
	}
	use_callback();
	if (!wait_deferred_calls())
		return RESULT_SCRIPT_FAILED;
	stop_core();
	if (os_atomic_load_long(&undone) != expected || count_lines("the callback runs") != runs) {
		fprintf(stderr, "undone %ld times; the callback ran %zu times, %zu before the unload\n",
			os_atomic_load_long(&undone), count_lines("the callback runs"), runs);
		return RESULT_CALL_FAILED;
	}
	return RESULT_OK;
}

/* ------------------------------------------------------------------------ */

static bool have_display(void)
{
	const char *display = getenv("DISPLAY");
	return display && *display;
}

/* The scenario's result, or -1 with a message when it crashed or hung. */
static int run_in_child(enum result (*scenario)(const char *), const char *param)
{
	fflush(stderr);
	pid_t pid = fork();
	if (pid == 0) {
		signal(SIGSEGV, SIG_DFL);
		signal(SIGBUS, SIG_DFL);
		signal(SIGILL, SIG_DFL);
		signal(SIGFPE, SIG_DFL);
		signal(SIGABRT, SIG_DFL);
		int r = (int)scenario(param);
		fflush(stderr);
		_exit(r);
	}
	if (pid < 0) {
		fprintf(stderr, "fork failed\n");
		return -1;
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
		fprintf(stderr, "%s: not finished within %d ms\n", param, CHILD_TIMEOUT_MS);
		return -1;
	}
	if (WIFSIGNALED(status)) {
		fprintf(stderr, "%s: crashed with signal %d\n", param, WTERMSIG(status));
		return -1;
	}
	return WEXITSTATUS(status);
}

static void a_call_keeps_its_script_while_another_script_runs(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();

	int r = run_in_child(run_two_scripts, "two scripts");
	if (r == RESULT_SETUP_FAILED)
		skip();
	assert_int_equal(r, RESULT_OK);
}

static void a_script_loads_while_another_one_ticks(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();

	int r = run_in_child(run_load_during_tick, "load during a tick");
	if (r == RESULT_SETUP_FAILED)
		skip();
	assert_int_equal(r, RESULT_OK);
}

/* Reports every call that fails, not only the first one. */
static void run_own_thread_calls(void)
{
	if (!have_display())
		skip();

	size_t failed = 0;
	for (size_t i = 0; i < OBS_COUNTOF(own_thread_calls); i++) {
		int r = run_in_child(run_own_thread_call, own_thread_calls[i].name);
		if (r == RESULT_SETUP_FAILED)
			skip();
		if (r != RESULT_OK) {
			fprintf(stderr, "FAILED: %s (result %d)\n", own_thread_calls[i].name, r);
			failed++;
		}
	}
	assert_int_equal(failed, 0);
}

static void a_waiting_script_can_call_from_its_thread(void **state)
{
	UNUSED_PARAMETER(state);
	when = WHEN_UPDATE_WAITS;
	run_own_thread_calls();
}

static void a_late_call_on_a_thread_logs_an_error(void **state)
{
	UNUSED_PARAMETER(state);
	when = WHEN_NO_SCRIPT_RUNS;
	run_own_thread_calls();
}

static void a_late_call_is_not_taken_for_the_running_script(void **state)
{
	UNUSED_PARAMETER(state);
	when = WHEN_OTHER_SCRIPT_RUNS;
	run_own_thread_calls();
}

static void run_one(enum result (*scenario)(const char *), const char *name)
{
	if (!have_display())
		skip();
	int r = run_in_child(scenario, name);
	if (r == RESULT_SETUP_FAILED)
		skip();
	assert_int_equal(r, RESULT_OK);
}

static void a_nested_call_does_not_hide_the_outer_script(void **state)
{
	UNUSED_PARAMETER(state);
	run_one(run_nested_call, "nested call");
}

static void a_script_can_call_from_threads_in_all_its_functions(void **state)
{
	UNUSED_PARAMETER(state);
	run_one(run_places, "places");
}

static void a_thread_that_outlives_its_script_gets_an_error(void **state)
{
	UNUSED_PARAMETER(state);
	unload_during_update = false;
	run_one(run_unload, "unload after the call");
}

static void a_script_unloaded_during_its_call_is_not_used(void **state)
{
	UNUSED_PARAMETER(state);
	unload_during_update = true;
	run_one(run_unload, "unload during the call");
}

static void a_freed_script_is_not_used_on_its_own_thread(void **state)
{
	UNUSED_PARAMETER(state);
	run_one(run_freed, "its own call");
}

static void a_nested_call_does_not_bring_a_freed_script_back(void **state)
{
	UNUSED_PARAMETER(state);
	run_one(run_freed, "its call of another script");
}

static void a_freed_script_is_not_taken_for_the_outer_one(void **state)
{
	UNUSED_PARAMETER(state);
	run_one(run_freed, "another script's call of it");
}

static void a_callback_removed_while_it_waits_does_not_run(void **state)
{
	UNUSED_PARAMETER(state);
	run_one(run_removed_while_waiting, "removed while waiting");
}

static void a_callback_added_in_script_unload_does_not_run(void **state)
{
	UNUSED_PARAMETER(state);
	run_one(run_late_callback, "script_unload");
}

static void a_callback_of_a_script_that_failed_to_load_does_not_run(void **state)
{
	UNUSED_PARAMETER(state);
	run_one(run_late_callback, "failed load");
}

static void a_call_that_waits_lets_other_scripts_run(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();

	size_t failed = 0;
	for (size_t i = 0; i < OBS_COUNTOF(waiting_calls); i++) {
		int r = run_in_child(run_waiting_call, waiting_calls[i].name);
		if (r != RESULT_OK) {
			fprintf(stderr, "FAILED: %s (result %d)\n", waiting_calls[i].name, r);
			failed++;
		}
	}
	assert_int_equal(failed, 0);
}

static void a_list_that_cannot_be_built_gives_its_references_back(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();

	size_t failed = 0;
	for (size_t i = 0; i < OBS_COUNTOF(failing_calls); i++) {
		int r = run_in_child(run_failing_list, failing_calls[i]);
		if (r != RESULT_OK) {
			fprintf(stderr, "FAILED: %s (result %d)\n", failing_calls[i], r);
			failed++;
		}
	}
	assert_int_equal(failed, 0);
}

static void a_call_interrupted_by_an_unload_is_undone_once(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();

	size_t failed = 0;
	for (size_t i = 0; i < OBS_COUNTOF(interrupted_cases); i++) {
		int r = run_in_child(run_interrupted_call, interrupted_cases[i].name);
		if (r != RESULT_OK) {
			fprintf(stderr, "FAILED: %s (result %d)\n", interrupted_cases[i].name, r);
			failed++;
		}
	}
	assert_int_equal(failed, 0);
}

int main(void)
{
	/* No __pycache__ next to the scripts. */
	setenv("PYTHONDONTWRITEBYTECODE", "1", 1);

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(a_call_keeps_its_script_while_another_script_runs),
		cmocka_unit_test(a_script_loads_while_another_one_ticks),
		cmocka_unit_test(a_waiting_script_can_call_from_its_thread),
		cmocka_unit_test(a_late_call_on_a_thread_logs_an_error),
		cmocka_unit_test(a_late_call_is_not_taken_for_the_running_script),
		cmocka_unit_test(a_nested_call_does_not_hide_the_outer_script),
		cmocka_unit_test(a_script_can_call_from_threads_in_all_its_functions),
		cmocka_unit_test(a_thread_that_outlives_its_script_gets_an_error),
		cmocka_unit_test(a_script_unloaded_during_its_call_is_not_used),
		cmocka_unit_test(a_freed_script_is_not_used_on_its_own_thread),
		cmocka_unit_test(a_nested_call_does_not_bring_a_freed_script_back),
		cmocka_unit_test(a_freed_script_is_not_taken_for_the_outer_one),
		cmocka_unit_test(a_callback_removed_while_it_waits_does_not_run),
		cmocka_unit_test(a_callback_added_in_script_unload_does_not_run),
		cmocka_unit_test(a_callback_of_a_script_that_failed_to_load_does_not_run),
		cmocka_unit_test(a_call_that_waits_lets_other_scripts_run),
		cmocka_unit_test(a_list_that_cannot_be_built_gives_its_references_back),
		cmocka_unit_test(a_call_interrupted_by_an_unload_is_undone_once),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
