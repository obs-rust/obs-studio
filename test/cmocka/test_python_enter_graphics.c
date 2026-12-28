/* A Python script waits in obs_enter_graphics() while the thread that holds
 * the graphics lock calls another script (#8201).
 *
 * The call kept the GIL while it waited for the lock, and the holder of the
 * lock waited for the GIL to run the other script's signal handler, so neither
 * got on. In OBS the holder is the graphics thread, and video stops.
 *
 * The scripts are real ones, loaded through obs-scripting. The case runs in a
 * child process with a limit, so a deadlock is a failure, not a hang.
 *
 * libobs needs an X display on Linux, so the test skips without one (run under
 * xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

#include <obs.h>
#include <obs-scripting.h>
#include <util/dstr.h>
#include <util/platform.h>
#include <util/threading.h>

#define STEP_TIMEOUT_MS 10000
#define SIGNAL "python_enter_graphics_test"

enum result {
	RESULT_OK = 0,
	RESULT_SETUP_FAILED = 1,
	RESULT_SCRIPT_FAILED = 2,
	RESULT_DEADLOCK = 3,
	RESULT_NO_HANDLER = 4,
	RESULT_NOT_ENTERED = 5,
	RESULT_SKIPPED = 77,
};

static const char *handler_text = "import obspython as obs\n"
				  "\n"
				  "def on_signal(calldata):\n"
				  "    obs.script_log(obs.LOG_INFO, 'handler ran')\n"
				  "\n"
				  "def script_load(settings):\n"
				  "    handler = obs.obs_get_signal_handler()\n"
				  "    obs.signal_handler_connect(handler, '" SIGNAL "', on_signal)\n";
static const char *drawing_text = "import obspython as obs\n"
				  "\n"
				  "def script_load(settings):\n"
				  "    obs.script_log(obs.LOG_INFO, 'enters graphics')\n"
				  "    obs.obs_enter_graphics()\n"
				  "    obs.obs_leave_graphics()\n"
				  "    obs.script_log(obs.LOG_INFO, 'left graphics')\n";

static os_event_t *locked;
static os_event_t *entering;
static os_event_t *finished;
static volatile bool holding;
static volatile bool handler_ran_under_lock;
static volatile bool left;

/* Runs on the thread that logs, with the GIL held. */
static void script_log(void *param, obs_script_t *script, int level, const char *msg)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(script);
	if (level <= LOG_WARNING)
		fprintf(stderr, "script: %s\n", msg);
	if (strstr(msg, "enters graphics"))
		os_event_signal(entering);
	if (strstr(msg, "handler ran"))
		os_atomic_set_bool(&handler_ran_under_lock, os_atomic_load_bool(&holding));
	if (strstr(msg, "left graphics"))
		os_atomic_set_bool(&left, true);
}

/* Scripts are Python modules, so each needs a name of its own. */
static obs_script_t *load_script(const char *name, const char *text)
{
	const char *tmp = getenv("TMPDIR");
	struct dstr path = {0};
	obs_script_t *script = NULL;

	dstr_printf(&path, "%s/test_python_enter_graphics_%d_%s.py", tmp && *tmp ? tmp : "/tmp", (int)getpid(), name);
	if (os_quick_write_utf8_file(path.array, text, strlen(text), false))
		script = obs_script_create(path.array, NULL);
	os_unlink(path.array);
	dstr_free(&path);

	if (script && !obs_script_loaded(script)) {
		obs_script_destroy(script);
		script = NULL;
	}
	return script;
}

/* The graphics thread, in the middle of a frame. */
static void *hold_graphics(void *unused)
{
	UNUSED_PARAMETER(unused);
	obs_enter_graphics();
	os_atomic_set_bool(&holding, true);
	os_event_signal(locked);

	/* The script goes from its log line to the lock. If this were too
	 * short the case would pass without the fix, never fail with it. */
	os_event_wait(entering);
	os_sleep_ms(200);

	uint8_t stack[128];
	struct calldata cd;
	calldata_init_fixed(&cd, stack, sizeof(stack));
	signal_handler_signal(obs_get_signal_handler(), SIGNAL, &cd);

	os_atomic_set_bool(&holding, false);
	obs_leave_graphics();
	return NULL;
}

static void *run_scripts(void *param)
{
	enum result *result = param;
	pthread_t holder;

	*result = RESULT_SCRIPT_FAILED;
	obs_script_t *handler = load_script("handler", handler_text);
	if (handler && pthread_create(&holder, NULL, hold_graphics, NULL) == 0) {
		os_event_wait(locked);
		obs_script_t *drawing = load_script("drawing", drawing_text);
		pthread_join(holder, NULL);
		if (drawing)
			*result = RESULT_OK;
		obs_script_destroy(drawing);
	}
	obs_script_destroy(handler);
	os_event_signal(finished);
	return NULL;
}

static enum result child(void)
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
	if (!obs_startup("en-US", NULL, NULL))
		return RESULT_SKIPPED;
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS)
		return RESULT_SETUP_FAILED;
	obs_scripting_set_log_callback(script_log, NULL);
	if (!obs_scripting_load() || !signal_handler_add(obs_get_signal_handler(), "void " SIGNAL "()") ||
	    os_event_init(&locked, OS_EVENT_TYPE_MANUAL) != 0 || os_event_init(&entering, OS_EVENT_TYPE_MANUAL) != 0 ||
	    os_event_init(&finished, OS_EVENT_TYPE_MANUAL) != 0)
		return RESULT_SETUP_FAILED;

	enum result result;
	pthread_t scripts;
	if (pthread_create(&scripts, NULL, run_scripts, &result) != 0)
		return RESULT_SETUP_FAILED;
	if (os_event_timedwait(finished, STEP_TIMEOUT_MS) != 0)
		return RESULT_DEADLOCK;
	pthread_join(scripts, NULL);
	obs_scripting_unload();
	obs_shutdown();

	if (result != RESULT_OK)
		return result;
	if (!os_atomic_load_bool(&handler_ran_under_lock))
		return RESULT_NO_HANDLER;
	return os_atomic_load_bool(&left) ? RESULT_OK : RESULT_NOT_ENTERED;
}

static void a_script_waits_for_graphics_while_its_holder_calls_another_script(void **state)
{
	UNUSED_PARAMETER(state);
	fflush(NULL);
	pid_t pid = fork();
	assert_true(pid >= 0);
	if (pid == 0) {
		enum result result = child();
		fflush(NULL);
		_exit(result);
	}
	int status;
	assert_int_equal(waitpid(pid, &status, 0), pid);
	assert_true(WIFEXITED(status));
	if (WEXITSTATUS(status) == RESULT_SKIPPED) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		skip();
	}
	assert_int_equal(WEXITSTATUS(status), RESULT_OK);
}

int main(void)
{
	/* No __pycache__ next to the scripts. */
	setenv("PYTHONDONTWRITEBYTECODE", "1", 1);

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(a_script_waits_for_graphics_while_its_holder_calls_another_script),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
