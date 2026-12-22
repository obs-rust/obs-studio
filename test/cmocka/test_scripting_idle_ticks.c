/* #7458: an idle scripting tick must not touch the tick/timer mutexes. The
 * production lua_tick/python_tick are extracted at configure time and compiled
 * here against counting pthread_mutex_lock doubles and stubbed script calls.
 * No LuaJIT or Python link is required; the characterization is the lock
 * acquisition count, not interpreter behaviour. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
#include <stdbool.h>
#include <stdint.h>
#include <pthread.h>

/* ---- minimal stand-ins for the scripting types ---- */

typedef struct lua_State lua_State;
typedef struct _object PyObject;

struct script_callback {
	bool removed;
};

struct lua_obs_callback {
	struct script_callback base;
	lua_State *script;
	int reg_idx;
};

struct python_obs_callback {
	struct script_callback base;
	PyObject *func;
};

struct obs_lua_script {
	lua_State *script;
	pthread_mutex_t mutex;
	int tick;
	struct obs_lua_script *next_tick;
};

struct obs_python_script {
	PyObject *tick;
	struct obs_python_script *next_tick;
};

struct lua_obs_timer {
	struct lua_obs_timer *next;
	struct lua_obs_timer **p_prev_next;
	uint64_t last_ts;
	uint64_t interval;
};

struct python_obs_timer {
	struct python_obs_timer *next;
	struct python_obs_timer **p_prev_next;
	uint64_t last_ts;
	uint64_t interval;
};

/* ---- shared observation counters ---- */

static unsigned int lua_lock_count;
static unsigned int python_lock_count;
static unsigned int lua_tick_calls;
static unsigned int python_tick_calls;
static unsigned int timer_call_count;

/* Fast-path counters. Inert before the fix; the extracted tick reads them
 * after it, so the harness owns and sets them in both states. */
static volatile long lua_tick_scripts;
static volatile long lua_timers;
static volatile long python_tick_scripts;
static volatile long python_timers;

/* ---- shared stubs used by both extracted ticks ---- */

static struct lua_obs_callback lua_cb;
static struct python_obs_callback python_cb;
static struct lua_obs_timer lua_timer_obj;
static struct python_obs_timer python_timer_obj;

static uint64_t obs_get_video_frame_time(void)
{
	return 0;
}

static void timer_call(struct script_callback *p_cb)
{
	(void)p_cb;
	timer_call_count++;
}

static bool script_callback_removed(struct script_callback *cb)
{
	return cb->removed;
}

#ifndef UNUSED_PARAMETER
#define UNUSED_PARAMETER(x) ((void)(x))
#endif

#define Py_XDECREF(ptr) ((void)(ptr))

/* ================= Lua phase ================= */

static pthread_mutex_t lua_tick_mutex;
static pthread_mutex_t lua_timer_mutex;
static struct obs_lua_script *lua_first_tick_script;
static struct lua_obs_timer *lua_first_timer;
static struct obs_lua_script *current_lua_script;

static int lua_test_lock(pthread_mutex_t *mutex)
{
	lua_lock_count++;
	return pthread_mutex_lock(mutex);
}

static int lua_test_unlock(pthread_mutex_t *mutex)
{
	return pthread_mutex_unlock(mutex);
}

static long lua_test_atomic_load(const volatile long *value)
{
	return *value;
}

static bool call_func_(lua_State *script, int reg_idx, int args, int rets, const char *func, const char *display_name)
{
	(void)script;
	(void)reg_idx;
	(void)args;
	(void)rets;
	(void)func;
	(void)display_name;
	lua_tick_calls++;
	return true;
}

static void lua_pushnumber(lua_State *script, double value)
{
	(void)script;
	(void)value;
}

static struct lua_obs_callback *lua_obs_timer_cb(struct lua_obs_timer *timer)
{
	(void)timer;
	return &lua_cb;
}

static void lua_obs_timer_remove(struct lua_obs_timer *timer)
{
	(void)timer;
}

#define tick_mutex lua_tick_mutex
#define timer_mutex lua_timer_mutex
#define first_tick_script lua_first_tick_script
#define first_timer lua_first_timer
#define tick_scripts lua_tick_scripts
#define timers lua_timers
#define pthread_mutex_lock lua_test_lock
#define pthread_mutex_unlock lua_test_unlock
#define os_atomic_load_long lua_test_atomic_load
#include "lua-tick-under-test.h"
#undef tick_mutex
#undef timer_mutex
#undef first_tick_script
#undef first_timer
#undef tick_scripts
#undef timers
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef os_atomic_load_long

/* ================= Python phase ================= */

static pthread_mutex_t python_tick_mutex;
static pthread_mutex_t python_timer_mutex;
static struct obs_python_script *python_first_tick_script;
static struct python_obs_timer *python_first_timer;
static struct obs_python_script *cur_python_script;

static int python_test_lock(pthread_mutex_t *mutex)
{
	python_lock_count++;
	return pthread_mutex_lock(mutex);
}

static int python_test_unlock(pthread_mutex_t *mutex)
{
	return pthread_mutex_unlock(mutex);
}

static long python_test_atomic_load(const volatile long *value)
{
	return *value;
}

static void lock_python(void) {}

static void unlock_python(void) {}

static void py_error(void) {}

static PyObject *Py_BuildValue(const char *format, ...)
{
	(void)format;
	return (PyObject *)1;
}

static PyObject *PyObject_CallObject(PyObject *callable, PyObject *args)
{
	(void)callable;
	(void)args;
	python_tick_calls++;
	return NULL;
}

static struct python_obs_callback *python_obs_timer_cb(struct python_obs_timer *timer)
{
	(void)timer;
	return &python_cb;
}

static void python_obs_timer_remove(struct python_obs_timer *timer)
{
	(void)timer;
}

#define tick_mutex python_tick_mutex
#define timer_mutex python_timer_mutex
#define first_tick_script python_first_tick_script
#define first_timer python_first_timer
#define tick_scripts python_tick_scripts
#define timers python_timers
#define pthread_mutex_lock python_test_lock
#define pthread_mutex_unlock python_test_unlock
#define os_atomic_load_long python_test_atomic_load
#include "python-tick-under-test.h"
#undef tick_mutex
#undef timer_mutex
#undef first_tick_script
#undef first_timer
#undef tick_scripts
#undef timers
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef os_atomic_load_long

/* ---- fixtures ---- */

#define IDLE_TICKS 100000

static int setup(void **state)
{
	(void)state;
	lua_lock_count = python_lock_count = 0;
	lua_tick_calls = python_tick_calls = timer_call_count = 0;
	lua_tick_scripts = lua_timers = 0;
	python_tick_scripts = python_timers = 0;
	lua_first_tick_script = NULL;
	lua_first_timer = NULL;
	python_first_tick_script = NULL;
	python_first_timer = NULL;
	current_lua_script = NULL;
	cur_python_script = NULL;
	if (pthread_mutex_init(&lua_tick_mutex, NULL) != 0)
		return 1;
	if (pthread_mutex_init(&lua_timer_mutex, NULL) != 0)
		return 1;
	if (pthread_mutex_init(&python_tick_mutex, NULL) != 0)
		return 1;
	if (pthread_mutex_init(&python_timer_mutex, NULL) != 0)
		return 1;
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	pthread_mutex_destroy(&lua_tick_mutex);
	pthread_mutex_destroy(&lua_timer_mutex);
	pthread_mutex_destroy(&python_tick_mutex);
	pthread_mutex_destroy(&python_timer_mutex);
	return 0;
}

/* ---- tests ---- */

static void lua_idle_ticks_take_no_locks(void **state)
{
	(void)state;
	for (int i = 0; i < IDLE_TICKS; i++)
		lua_tick(NULL, 1.0f);
	assert_int_equal(lua_lock_count, 0);
	assert_int_equal(lua_tick_calls, 0);
}

static void python_idle_ticks_take_no_locks(void **state)
{
	(void)state;
	for (int i = 0; i < IDLE_TICKS; i++)
		python_tick(NULL, 1.0f);
	assert_int_equal(python_lock_count, 0);
	assert_int_equal(python_tick_calls, 0);
}

static void lua_registered_tick_script_fires(void **state)
{
	(void)state;
	struct obs_lua_script script = {0};
	assert_int_equal(pthread_mutex_init(&script.mutex, NULL), 0);
	script.tick = 1;
	lua_first_tick_script = &script;
	lua_tick_scripts = 1;
	lua_tick(NULL, 1.0f);
	assert_int_equal(lua_tick_calls, 1);
	pthread_mutex_destroy(&script.mutex);
}

static void python_registered_tick_script_fires(void **state)
{
	(void)state;
	struct obs_python_script script = {0};
	script.tick = (PyObject *)1;
	python_first_tick_script = &script;
	python_tick_scripts = 1;
	python_tick(NULL, 1.0f);
	assert_int_equal(python_tick_calls, 1);
}

static void lua_registered_timer_fires(void **state)
{
	(void)state;
	lua_timer_obj.next = NULL;
	lua_timer_obj.last_ts = 0;
	lua_timer_obj.interval = 0;
	lua_first_timer = &lua_timer_obj;
	lua_timers = 1;
	lua_cb.base.removed = false;
	timer_call_count = 0;
	lua_tick(NULL, 1.0f);
	assert_int_equal(timer_call_count, 1);
}

static void python_registered_timer_fires(void **state)
{
	(void)state;
	python_timer_obj.next = NULL;
	python_timer_obj.last_ts = 0;
	python_timer_obj.interval = 0;
	python_first_timer = &python_timer_obj;
	python_timers = 1;
	python_cb.base.removed = false;
	timer_call_count = 0;
	python_tick(NULL, 1.0f);
	assert_int_equal(timer_call_count, 1);
}

int main(void)
{
	/* Atomic-load doubles are only referenced by the fixed implementation;
	 * keep them defined for a reproducible RED. */
	(void)lua_test_atomic_load;
	(void)python_test_atomic_load;
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(lua_idle_ticks_take_no_locks, setup, teardown),
		cmocka_unit_test_setup_teardown(python_idle_ticks_take_no_locks, setup, teardown),
		cmocka_unit_test_setup_teardown(lua_registered_tick_script_fires, setup, teardown),
		cmocka_unit_test_setup_teardown(python_registered_tick_script_fires, setup, teardown),
		cmocka_unit_test_setup_teardown(lua_registered_timer_fires, setup, teardown),
		cmocka_unit_test_setup_teardown(python_registered_timer_fires, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}