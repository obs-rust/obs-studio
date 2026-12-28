/* obs_add_tick_callback() called from a Python script (#7943).
 *
 * A script runs with the GIL held. The graphics thread calls the tick
 * callbacks with libobs' callback list lock held, and a Python tick callback
 * then waits for the GIL. A script that waited for the list lock with the GIL
 * held could therefore stop both threads for good.
 *
 * Each scenario loads a real Python script through obs-scripting. A C tick
 * callback, the "gate", is registered first, so libobs calls it before every
 * Python one. When armed, it keeps the graphics thread inside the tick
 * callbacks (list lock held) while script_update() runs on another thread.
 * The script reports its steps through script_log(), whose C callback runs
 * inside the script's call with the GIL held. Every wait has a limit and each
 * scenario runs in a child process, so a deadlock is a failure and not a hang.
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
#include <obs-scripting.h>
#include <util/dstr.h>
#include <util/platform.h>
#include <util/threading.h>

/* How long the gate keeps the list lock while the script does not get on. */
#define GATE_TIMEOUT_MS 2000
/* How long the script's thread may take in total. */
#define CALL_TIMEOUT_MS 10000
/* Watchdog for the whole child. */
#define CHILD_TIMEOUT_MS 60000
/* How long a script keeps the GIL so that the graphics thread, already past
 * the gate, waits for it in the Python callback. */
#define GIL_HOLD_MS 300

static const char *script_text = "import sys\n"
				 "import obspython as obs\n"
				 "\n"
				 "def say(text):\n"
				 "    obs.script_log(obs.LOG_INFO, text)\n"
				 "\n"
				 "def first(seconds):\n"
				 "    say('first ticked')\n"
				 "\n"
				 "def second(seconds):\n"
				 "    say('second ticked')\n"
				 "\n"
				 "def script_update(settings):\n"
				 "    step = obs.obs_data_get_string(settings, 'step')\n"
				 "    if step == 'add':\n"
				 "        obs.obs_add_tick_callback(first)\n"
				 "        say('script done')\n"
				 "    elif step == 'add and remove':\n"
				 "        obs.obs_add_tick_callback(first)\n"
				 "        obs.obs_add_tick_callback(second)\n"
				 "        obs.obs_remove_tick_callback(second)\n"
				 "        say('script done')\n"
				 "    elif step == 'remove while waiting':\n"
				 "        say('hold the GIL')\n"
				 "        obs.obs_remove_tick_callback(first)\n";
/* Makes the graphics thread need the GIL on every frame. */
static const char *script_tick_text = "\n"
				      "def script_tick(seconds):\n"
				      "    pass\n";
/* Instead of script_tick when the graphics thread has to wait for the GIL in
 * the tick callback itself: a thread then keeps the GIL until it is done, so
 * the script removes the callback before the graphics thread gets on. */
static const char *keep_gil_text = "\n"
				   "sys.setswitchinterval(1000)\n";

enum scenario {
	SCENARIO_ADD,
	SCENARIO_ADD_THEN_REMOVE,
	SCENARIO_ADD_THEN_UNLOAD,
	SCENARIO_REMOVE_WHILE_CALLBACK_WAITS,
};

enum result {
	RESULT_OK = 0,
	RESULT_SETUP_FAILED = 1,
	RESULT_SCRIPT_FAILED = 2,
	RESULT_NO_TICKS = 3,
	RESULT_ADD_WAITS_FOR_LIST_LOCK = 4,
	RESULT_DEADLOCK = 5,
	RESULT_NOT_CALLED = 6,
	RESULT_CALLED_AFTER_REMOVE = 7,
};

static char *script_path;
static obs_script_t *script;

static volatile bool gate_armed;
static volatile bool gate_timed_out;
static volatile long ticks;
static volatile long first_ticks;
static volatile long second_ticks;
static os_event_t *gate_entered;
static os_event_t *script_done;

/* The gate runs on the graphics thread, inside the tick callbacks. */
static void gate_tick(void *param, float seconds)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(seconds);

	os_atomic_inc_long(&ticks);
	if (!os_atomic_exchange_bool(&gate_armed, false))
		return;

	os_event_signal(gate_entered);
	if (os_event_timedwait(script_done, GATE_TIMEOUT_MS) != 0)
		os_atomic_set_bool(&gate_timed_out, true);
}

static bool wait_ticks(long count)
{
	const long target = os_atomic_load_long(&ticks) + count;
	for (int i = 0; i < CALL_TIMEOUT_MS / 10; i++) {
		if (os_atomic_load_long(&ticks) >= target)
			return true;
		os_sleep_ms(10);
	}
	return false;
}

static bool wait_called(volatile long *count)
{
	for (int i = 0; i < CALL_TIMEOUT_MS / 10; i++) {
		if (os_atomic_load_long(count) > 0)
			return true;
		os_sleep_ms(10);
	}
	return false;
}

/* Runs on the thread that calls script_log(), with the GIL held. */
static void script_log(void *param, obs_script_t *s, int lvl, const char *msg)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(s);

	if (strstr(msg, "first ticked"))
		os_atomic_inc_long(&first_ticks);
	else if (strstr(msg, "second ticked"))
		os_atomic_inc_long(&second_ticks);
	else if (strstr(msg, "hold the GIL"))
		os_sleep_ms(GIL_HOLD_MS);
	else if (strstr(msg, "script done") && script)
		/* An unload step still has to destroy the script. */
		os_event_signal(script_done);
	else if (lvl <= LOG_WARNING)
		fprintf(stderr, "script: %s\n", msg);
}

struct call_job {
	enum scenario scenario;
	os_event_t *done;
};

static void run_step(const char *step)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "step", step);
	obs_script_update(script, settings);
	obs_data_release(settings);
}

static void *call_thread(void *param)
{
	struct call_job *job = param;

	switch (job->scenario) {
	case SCENARIO_ADD:
		run_step("add");
		break;
	case SCENARIO_ADD_THEN_REMOVE:
		run_step("add and remove");
		break;
	case SCENARIO_ADD_THEN_UNLOAD: {
		obs_script_t *unloaded = script;
		obs_data_t *settings = obs_data_create();
		obs_data_set_string(settings, "step", "add");
		script = NULL; /* "script done" must not open the gate yet */
		obs_script_update(unloaded, settings);
		obs_data_release(settings);
		obs_script_destroy(unloaded);
		os_event_signal(script_done);
		break;
	}
	case SCENARIO_REMOVE_WHILE_CALLBACK_WAITS:
		run_step("remove while waiting");
		break;
	}

	os_event_signal(job->done);
	return NULL;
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

static enum result run_scenario(enum scenario scenario)
{
	if (os_event_init(&gate_entered, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&script_done, OS_EVENT_TYPE_MANUAL) != 0)
		return RESULT_SETUP_FAILED;
	if (!init_core())
		return RESULT_SETUP_FAILED;

	/* Before obs_scripting_load(), so that it runs before python_tick(). */
	obs_add_tick_callback(gate_tick, NULL);
	if (!wait_ticks(2))
		return RESULT_NO_TICKS;

	obs_scripting_set_log_callback(script_log, NULL);
	if (!obs_scripting_load())
		return RESULT_SCRIPT_FAILED;
	script = obs_script_create(script_path, NULL);
	if (!script || !obs_script_loaded(script)) {
		fprintf(stderr, "the Python script did not load\n");
		return RESULT_SCRIPT_FAILED;
	}

	const bool gated = scenario != SCENARIO_REMOVE_WHILE_CALLBACK_WAITS;
	if (gated) {
		os_atomic_set_bool(&gate_armed, true);
		if (os_event_timedwait(gate_entered, CALL_TIMEOUT_MS) != 0)
			return RESULT_NO_TICKS;
	} else {
		run_step("add");
		if (!wait_called(&first_ticks))
			return RESULT_NOT_CALLED;
	}

	struct call_job job = {.scenario = scenario};
	pthread_t thread;
	if (os_event_init(&job.done, OS_EVENT_TYPE_MANUAL) != 0 ||
	    pthread_create(&thread, NULL, call_thread, &job) != 0)
		return RESULT_SETUP_FAILED;
	if (os_event_timedwait(job.done, CALL_TIMEOUT_MS) != 0) {
		const long before = os_atomic_load_long(&ticks);
		os_sleep_ms(500);
		fprintf(stderr, "the script did not return within %d ms; %ld ticks in the next 500 ms\n",
			CALL_TIMEOUT_MS, os_atomic_load_long(&ticks) - before);
		return RESULT_DEADLOCK;
	}
	pthread_join(thread, NULL);
	os_event_destroy(job.done);

	if (os_atomic_load_bool(&gate_timed_out)) {
		fprintf(stderr, "the script waited for the graphics thread's tick callbacks\n");
		return RESULT_ADD_WAITS_FOR_LIST_LOCK;
	}

	if (scenario == SCENARIO_ADD || scenario == SCENARIO_ADD_THEN_REMOVE) {
		if (!wait_called(&first_ticks)) {
			fprintf(stderr, "the added callback was never called\n");
			return RESULT_NOT_CALLED;
		}
	}

	/* From here on the removed callbacks must stay silent. */
	const long first_before = os_atomic_load_long(&first_ticks);
	if (!wait_ticks(15))
		return RESULT_NO_TICKS;
	const long first_after = os_atomic_load_long(&first_ticks) - first_before;
	const bool first_removed = scenario == SCENARIO_ADD_THEN_UNLOAD ||
				   scenario == SCENARIO_REMOVE_WHILE_CALLBACK_WAITS;
	if (first_removed ? first_after != 0 : first_after == 0) {
		fprintf(stderr, "the first callback was called %ld times in 15 ticks\n", first_after);
		return first_removed ? RESULT_CALLED_AFTER_REMOVE : RESULT_NOT_CALLED;
	}
	if (scenario == SCENARIO_ADD_THEN_UNLOAD && first_before != 0) {
		fprintf(stderr, "a callback of the unloaded script was called %ld times\n", first_before);
		return RESULT_CALLED_AFTER_REMOVE;
	}
	if (os_atomic_load_long(&second_ticks) != 0) {
		fprintf(stderr, "the callback removed right after its add was called\n");
		return RESULT_CALLED_AFTER_REMOVE;
	}

	obs_script_destroy(script);
	if (!wait_ticks(2))
		return RESULT_NO_TICKS;
	obs_scripting_unload();
	obs_remove_tick_callback(gate_tick, NULL);
	obs_shutdown();
	return RESULT_OK;
}

static int run_in_child(enum scenario scenario)
{
	fflush(stderr);
	pid_t pid = fork();
	if (pid == 0) {
		signal(SIGSEGV, SIG_DFL);
		signal(SIGBUS, SIG_DFL);
		signal(SIGILL, SIG_DFL);
		signal(SIGFPE, SIG_DFL);
		signal(SIGABRT, SIG_DFL);
		int r = (int)run_scenario(scenario);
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
		fprintf(stderr, "scenario %d did not finish within %d ms\n", (int)scenario, CHILD_TIMEOUT_MS);
		fail();
	}
	if (WIFSIGNALED(status)) {
		fprintf(stderr, "scenario %d crashed with signal %d\n", (int)scenario, WTERMSIG(status));
		fail();
	}
	return WEXITSTATUS(status);
}

static void expect_ok(enum scenario scenario)
{
	const char *display = getenv("DISPLAY");
	if (!display || !*display)
		skip();

	struct dstr path = {0};
	struct dstr text = {0};
	const char *tmp = getenv("TMPDIR");
	dstr_printf(&path, "%s/test_python_tick_callback_add_%d_%d.py", tmp && *tmp ? tmp : "/tmp", (int)getpid(),
		    (int)scenario);
	dstr_copy(&text, script_text);
	dstr_cat(&text, scenario == SCENARIO_REMOVE_WHILE_CALLBACK_WAITS ? keep_gil_text : script_tick_text);
	const bool written = os_quick_write_utf8_file(path.array, text.array, text.len, false);
	dstr_free(&text);
	if (!written) {
		fprintf(stderr, "could not write %s\n", path.array);
		dstr_free(&path);
		fail();
	}
	script_path = path.array;

	int r = run_in_child(scenario);
	os_unlink(path.array);
	dstr_free(&path);
	script_path = NULL;

	if (r == RESULT_SETUP_FAILED)
		skip();
	assert_int_equal(r, RESULT_OK);
}

/* Adding does not wait for the tick callbacks that run at that moment, and
 * the callback is called afterwards. */
static void add_does_not_wait_for_running_callbacks(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok(SCENARIO_ADD);
}

/* A callback that the script removes before libobs has it is never called. */
static void callback_removed_right_after_add_is_never_called(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok(SCENARIO_ADD_THEN_REMOVE);
}

/* The same when the script is unloaded and freed before libobs has it. */
static void unload_right_after_add_drops_the_callback(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok(SCENARIO_ADD_THEN_UNLOAD);
}

/* The script removes the callback while the graphics thread waits for the GIL
 * to call it: its function is gone by the time the graphics thread gets on. */
static void callback_removed_while_it_waits_for_the_gil_is_not_called(void **state)
{
	UNUSED_PARAMETER(state);
	expect_ok(SCENARIO_REMOVE_WHILE_CALLBACK_WAITS);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(add_does_not_wait_for_running_callbacks),
		cmocka_unit_test(callback_removed_right_after_add_is_never_called),
		cmocka_unit_test(unload_right_after_add_drops_the_callback),
		cmocka_unit_test(callback_removed_while_it_waits_for_the_gil_is_not_called),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
