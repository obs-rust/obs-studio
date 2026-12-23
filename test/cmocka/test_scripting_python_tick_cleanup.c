/* #7458: the Python tick must not acquire the GIL twice per firing timer, must
 * not lock tick_mutex twice per frame, and must not allocate a fresh argument
 * tuple per frame. The production python_tick, timer_call and
 * obs_python_tick_callback are extracted at configure time and compiled here
 * against counting GIL/mutex/tuple doubles. No Python link is required; the
 * characterization is the acquisition and allocation counts, not interpreter
 * behaviour. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
#include <stdbool.h>
#include <stdint.h>
#include <pthread.h>

/* ---- minimal stand-ins for the scripting types ---- */

typedef struct _object PyObject;
#ifndef Py_ssize_t
typedef long Py_ssize_t;
#endif
typedef struct obs_script obs_script_t;

struct script_callback {
	bool removed;
	obs_script_t *script;
};

struct python_obs_callback {
	struct script_callback base;
	PyObject *func;
};

struct obs_python_script {
	PyObject *tick;
	struct obs_python_script *next_tick;
	struct obs_python_script **p_prev_next_tick;
};

struct python_obs_timer {
	struct python_obs_timer *next;
	struct python_obs_timer **p_prev_next;
	uint64_t last_ts;
	uint64_t interval;
};

/* ---- shared observation counters ---- */

static unsigned int gil_ensure_count;
static unsigned int gil_release_count;
static unsigned int tick_mutex_lock_count;
static unsigned int timer_mutex_lock_count;
static unsigned int tick_call_count;
static unsigned int tuple_build_count;

/* ---- registration counters mirroring the production atomics ----
 * The extracted python_tick reads os_atomic_load_long(&tick_scripts) and
 * (&timers) for its fast path and to guard the GIL acquisition. The harness
 * defines the counters and a plain load (single-threaded test, no barriers). */
static volatile long tick_scripts;
static volatile long timers;

#define os_atomic_load_long(ptr) (*(ptr))

/* ---- shared stubs ---- */

static struct python_obs_callback python_cb;
static struct python_obs_timer python_timer_obj;

static struct obs_python_script *cur_python_script;
static struct python_obs_callback *cur_python_cb;

static uint64_t obs_get_video_frame_time(void)
{
	return 0;
}

static void obs_remove_tick_callback(void (*tick)(void *param, float seconds), void *param)
{
	(void)tick;
	(void)param;
}

static bool script_callback_removed(struct script_callback *cb)
{
	return cb->removed;
}

#ifndef UNUSED_PARAMETER
#define UNUSED_PARAMETER(x) ((void)(x))
#endif

#define Py_XDECREF(ptr) ((void)(ptr))
#define Py_INCREF(ptr) ((void)(ptr))

/* ---- counting Python doubles ---- */

typedef int PyGILState_STATE;

/* When set, the GIL double marks the timer callback removed while it acquires
 * the GIL, emulating a script unload racing the tick's wait for the GIL. */
static bool remove_timer_on_gil_acquire;

static PyGILState_STATE PyGILState_Ensure(void)
{
	gil_ensure_count++;
	if (remove_timer_on_gil_acquire)
		python_cb.base.removed = true;
	return 0;
}

static void PyGILState_Release(PyGILState_STATE state)
{
	(void)state;
	gil_release_count++;
}

#define lock_python() PyGILState_STATE gstate = PyGILState_Ensure()
#define unlock_python() PyGILState_Release(gstate)

#ifndef PY_VERSION_HEX
#define PY_VERSION_HEX 0x03090000
#endif

static bool fail_argument;
#if PY_VERSION_HEX >= 0x03090000 && !RUNTIME_LINK
#define EXPECTED_TUPLES 0
static PyObject *PyFloat_FromDouble(double value)
{
	(void)value;
	return fail_argument ? NULL : (PyObject *)1;
}
#else
#define EXPECTED_TUPLES 100
static PyObject *Py_BuildValue(const char *format, ...)
{
	(void)format;
	tuple_build_count++;
	return fail_argument ? NULL : (PyObject *)1;
}
#endif

static PyObject *PyObject_CallObject(PyObject *callable, PyObject *args)
{
	(void)callable;
	(void)args;
	tick_call_count++;
	return NULL;
}

#if PY_VERSION_HEX >= 0x03090000 && !RUNTIME_LINK
static PyObject *PyObject_CallOneArg(PyObject *callable, PyObject *arg)
{
	(void)callable;
	assert_non_null(arg);
	tick_call_count++;
	return NULL;
}
#endif

static bool py_error(void)
{
	return false;
}

/* The extracted obs_python_tick_callback uses the lock_callback/unlock_callback
 * macros from the production header; mirror them here with counting doubles. */
#define lock_callback(cb)                                                \
	lock_python();                                                   \
	struct obs_python_script *__last_script = cur_python_script;     \
	struct python_obs_callback *__last_cb = cur_python_cb;           \
	cur_python_script = (struct obs_python_script *)cb->base.script; \
	cur_python_cb = cb
#define unlock_callback()                  \
	cur_python_cb = __last_cb;         \
	cur_python_script = __last_script; \
	unlock_python()

static pthread_mutex_t python_tick_mutex;
static pthread_mutex_t python_timer_mutex;
static struct obs_python_script *python_first_tick_script;
static struct python_obs_timer *python_first_timer;

static int python_test_lock(pthread_mutex_t *mutex)
{
	if (mutex == &python_tick_mutex)
		tick_mutex_lock_count++;
	else if (mutex == &python_timer_mutex)
		timer_mutex_lock_count++;
	return pthread_mutex_lock(mutex);
}

static int python_test_unlock(pthread_mutex_t *mutex)
{
	return pthread_mutex_unlock(mutex);
}

static inline struct python_obs_callback *python_obs_timer_cb(struct python_obs_timer *timer)
{
	(void)timer;
	return &python_cb;
}

static inline void python_obs_timer_remove(struct python_obs_timer *timer)
{
	(void)timer;
}

#define tick_mutex python_tick_mutex
#define timer_mutex python_timer_mutex
#define first_tick_script python_first_tick_script
#define first_timer python_first_timer
#define pthread_mutex_lock python_test_lock
#define pthread_mutex_unlock python_test_unlock

#include "python-timer-call-under-test.h"
#include "python-tick-callback-under-test.h"
#include "python-tick-cleanup-under-test.h"

#undef tick_mutex
#undef timer_mutex
#undef first_tick_script
#undef first_timer
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef lock_callback
#undef unlock_callback

/* ---- fixtures ---- */

static int setup(void **state)
{
	(void)state;
	gil_ensure_count = gil_release_count = 0;
	tick_mutex_lock_count = timer_mutex_lock_count = 0;
	tick_call_count = 0;
	tuple_build_count = 0;
	fail_argument = false;
	remove_timer_on_gil_acquire = false;
	tick_scripts = 0;
	timers = 0;
	python_first_tick_script = NULL;
	python_first_timer = NULL;
	cur_python_script = NULL;
	cur_python_cb = NULL;
	if (pthread_mutex_init(&python_tick_mutex, NULL) != 0)
		return 1;
	if (pthread_mutex_init(&python_timer_mutex, NULL) != 0)
		return 1;
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	pthread_mutex_destroy(&python_tick_mutex);
	pthread_mutex_destroy(&python_timer_mutex);
	return 0;
}

/* ---- tests ---- */

/* A firing timer must not acquire the GIL twice: the tick's timer loop calls
 * timer_call, which takes the GIL itself via lock_callback. The script section
 * releases the GIL before the timer loop, so exactly one acquisition happens. */
static void timer_call_does_not_reacquire_gil(void **state)
{
	(void)state;
	python_cb.base.removed = false;
	python_cb.func = (PyObject *)1;
	python_timer_obj.next = NULL;
	python_timer_obj.last_ts = 0;
	python_timer_obj.interval = 0;
	python_first_timer = &python_timer_obj;
	timers = 1; /* fast path passes; only timers registered */

	python_tick(NULL, 1.0f);

	/* One GIL acquisition (inside timer_call), one release. */
	assert_int_equal(gil_ensure_count, 1);
	assert_int_equal(gil_release_count, 1);
}

/* #7458: the outer GIL was removed from the timer loop, so a script unload can
 * mark the timer removed while the tick waits to acquire the GIL. timer_call
 * must recheck removal under the GIL and skip dispatch, balancing the release. */
static void timer_removed_during_gil_acquisition_is_skipped(void **state)
{
	(void)state;
	python_cb.base.removed = false;
	python_cb.func = (PyObject *)1;
	python_timer_obj.next = NULL;
	python_timer_obj.last_ts = 0;
	python_timer_obj.interval = 0;
	python_first_timer = &python_timer_obj;
	timers = 1; /* fast path passes; only timers registered */
	remove_timer_on_gil_acquire = true;

	python_tick(NULL, 1.0f);

	assert_int_equal(tick_call_count, 0);
	assert_int_equal(gil_ensure_count, 1);
	assert_int_equal(gil_release_count, 1);
}

/* A live timer still dispatches exactly once after the single GIL acquisition,
 * proving the recheck did not make the skip unconditional. */
static void live_timer_dispatches_once(void **state)
{
	(void)state;
	python_cb.base.removed = false;
	python_cb.func = (PyObject *)1;
	python_timer_obj.next = NULL;
	python_timer_obj.last_ts = 0;
	python_timer_obj.interval = 0;
	python_first_timer = &python_timer_obj;
	timers = 1; /* fast path passes; only timers registered */

	python_tick(NULL, 1.0f);

	assert_int_equal(tick_call_count, 1);
	assert_int_equal(gil_ensure_count, 1);
	assert_int_equal(gil_release_count, 1);
}

/* The tick must lock tick_mutex once per frame, not twice (probe + work). */
static void tick_locks_tick_mutex_once_per_frame(void **state)
{
	(void)state;
	struct obs_python_script script = {0};
	script.tick = (PyObject *)1;
	python_first_tick_script = &script;
	tick_scripts = 1; /* fast path passes; tick scripts registered */

	python_tick(NULL, 1.0f);

	assert_int_equal(tick_call_count, 1);
	assert_int_equal(tick_mutex_lock_count, 1);
}

/* The script tick must not build a fresh argument tuple every frame. */
static void tick_reuses_argument_tuple(void **state)
{
	(void)state;
	struct obs_python_script script = {0};
	script.tick = (PyObject *)1;
	python_first_tick_script = &script;
	tick_scripts = 1; /* fast path passes; tick scripts registered */

	for (int i = 0; i < 100; i++)
		python_tick(NULL, 1.0f);

	/* Only the compatibility path builds a fresh tuple for each tick. */
	assert_int_equal(tick_call_count, 100);
	assert_int_equal(tuple_build_count, EXPECTED_TUPLES);
}

/* The script-level tick callback must not build a tuple per frame either. */
static void tick_callback_reuses_argument_tuple(void **state)
{
	(void)state;
	python_cb.base.removed = false;
	python_cb.func = (PyObject *)1;

	for (int i = 0; i < 100; i++)
		obs_python_tick_callback(&python_cb, 1.0f);

	assert_int_equal(tick_call_count, 100);
	assert_int_equal(tuple_build_count, EXPECTED_TUPLES);
}

static void failed_argument_skips_both_callbacks(void **state)
{
	(void)state;
	struct obs_python_script script = {.tick = (PyObject *)1};
	python_first_tick_script = &script;
	tick_scripts = 1;
	python_cb.base.removed = false;
	python_cb.func = (PyObject *)1;
	fail_argument = true;
	python_tick(NULL, 1.0f);
	obs_python_tick_callback(&python_cb, 1.0f);
	assert_int_equal(tick_call_count, 0);
	assert_int_equal(gil_ensure_count, gil_release_count);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(failed_argument_skips_both_callbacks, setup, teardown),
		cmocka_unit_test_setup_teardown(live_timer_dispatches_once, setup, teardown),
		cmocka_unit_test_setup_teardown(timer_call_does_not_reacquire_gil, setup, teardown),
		cmocka_unit_test_setup_teardown(timer_removed_during_gil_acquisition_is_skipped, setup, teardown),
		cmocka_unit_test_setup_teardown(tick_locks_tick_mutex_once_per_frame, setup, teardown),
		cmocka_unit_test_setup_teardown(tick_reuses_argument_tuple, setup, teardown),
		cmocka_unit_test_setup_teardown(tick_callback_reuses_argument_tuple, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
