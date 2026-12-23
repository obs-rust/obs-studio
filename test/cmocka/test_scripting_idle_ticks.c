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
	struct obs_lua_script **p_prev_next_tick;
};

struct obs_python_script {
	PyObject *tick;
	struct obs_python_script *next_tick;
	struct obs_python_script **p_prev_next_tick;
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

static long lua_test_atomic_inc(volatile long *value)
{
	return ++(*value);
}

static long lua_test_atomic_dec(volatile long *value)
{
	return --(*value);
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

/* Stand-ins for the Lua C API used by the extracted registration block.
 * lua_obs_timer_init/remove themselves come from the production source. */
#define LUA_REGISTRYINDEX (-1000)

static int luaL_ref(lua_State *script, int tref)
{
	(void)script;
	(void)tref;
	return 1;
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
#define os_atomic_inc_long lua_test_atomic_inc
#define os_atomic_dec_long lua_test_atomic_dec
#include "lua-timer-fns-under-test.h"
#include "lua-tick-under-test.h"

/* Registration/removal blocks extracted from load_lua_script and
 * obs_lua_script_unload. The harness supplies the surrounding lock and,
 * for removal, the p_prev_next_tick guard; the extracted text carries the
 * counter maintenance and list surgery under test. */
static void harness_lua_register_tick(struct obs_lua_script *data, lua_State *script)
{
	pthread_mutex_lock(&tick_mutex);
#include "lua-tick-register-under-test.h"
}

static void harness_lua_unregister_tick(struct obs_lua_script *data)
{
	if (data->p_prev_next_tick) {
		pthread_mutex_lock(&tick_mutex);
#include "lua-tick-unregister-under-test.h"
	}
}

#undef tick_mutex
#undef timer_mutex
#undef first_tick_script
#undef first_timer
#undef tick_scripts
#undef timers
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef os_atomic_load_long
#undef os_atomic_inc_long
#undef os_atomic_dec_long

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

static long python_test_atomic_inc(volatile long *value)
{
	return ++(*value);
}

static long python_test_atomic_dec(volatile long *value)
{
	return --(*value);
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

#define tick_mutex python_tick_mutex
#define timer_mutex python_timer_mutex
#define first_tick_script python_first_tick_script
#define first_timer python_first_timer
#define tick_scripts python_tick_scripts
#define timers python_timers
#define pthread_mutex_lock python_test_lock
#define pthread_mutex_unlock python_test_unlock
#define os_atomic_load_long python_test_atomic_load
#define os_atomic_inc_long python_test_atomic_inc
#define os_atomic_dec_long python_test_atomic_dec
#include "python-timer-fns-under-test.h"
#include "python-tick-under-test.h"

/* Registration/removal blocks extracted from load_python_script and
 * obs_python_script_unload; see the Lua harness above for the contract. */
static void harness_python_register_tick(struct obs_python_script *data, PyObject *py_tick)
{
	pthread_mutex_lock(&tick_mutex);
#include "python-tick-register-under-test.h"
}

static void harness_python_unregister_tick(struct obs_python_script *data)
{
	if (data->p_prev_next_tick) {
		pthread_mutex_lock(&tick_mutex);
#include "python-tick-unregister-under-test.h"
	}
}

#undef tick_mutex
#undef timer_mutex
#undef first_tick_script
#undef first_timer
#undef tick_scripts
#undef timers
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef os_atomic_load_long
#undef os_atomic_inc_long
#undef os_atomic_dec_long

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

/* ---- transition coverage ----
 * Drive idle -> registration -> removal -> idle through the extracted
 * production registration/removal blocks (not hand-set counters), including
 * a second registration, so a missing increment or decrement cannot leave
 * callbacks skipped or the fast path disabled. */

static void lua_idle_to_registered_to_idle(void **state)
{
	(void)state;
	struct obs_lua_script script = {0};
	assert_int_equal(pthread_mutex_init(&script.mutex, NULL), 0);
	script.tick = 1;

	/* Idle: fast path, no locks, no calls. */
	lua_tick(NULL, 1.0f);
	assert_int_equal(lua_lock_count, 0);
	assert_int_equal(lua_tick_calls, 0);

	/* Registration through the extracted production block arms the counter. */
	harness_lua_register_tick(&script, NULL);
	assert_int_equal(lua_tick_scripts, 1);
	assert_ptr_equal(lua_first_tick_script, &script);
	assert_ptr_equal(script.p_prev_next_tick, &lua_first_tick_script);

	/* The registered callback now fires through the real list walk. */
	lua_tick(NULL, 1.0f);
	assert_int_equal(lua_tick_calls, 1);

	/* Removal through the extracted production block disarms it. */
	harness_lua_unregister_tick(&script);
	assert_int_equal(lua_tick_scripts, 0);
	assert_ptr_equal(lua_first_tick_script, NULL);
	assert_ptr_equal(script.p_prev_next_tick, NULL);
	assert_ptr_equal(script.next_tick, NULL);

	/* Idle again: the fast path skips the tick entirely. */
	unsigned int locks_after_removal = lua_lock_count;
	unsigned int calls_after_removal = lua_tick_calls;
	lua_tick(NULL, 1.0f);
	assert_int_equal(lua_lock_count, locks_after_removal);
	assert_int_equal(lua_tick_calls, calls_after_removal);

	/* Second registration re-arms counter and list. */
	harness_lua_register_tick(&script, NULL);
	assert_int_equal(lua_tick_scripts, 1);
	assert_ptr_equal(lua_first_tick_script, &script);
	lua_tick(NULL, 1.0f);
	assert_int_equal(lua_tick_calls, calls_after_removal + 1);

	pthread_mutex_destroy(&script.mutex);
}

static void python_idle_to_registered_to_idle(void **state)
{
	(void)state;
	struct obs_python_script script = {0};
	script.tick = (PyObject *)1;

	/* Idle: fast path, no locks, no calls. */
	python_tick(NULL, 1.0f);
	assert_int_equal(python_lock_count, 0);
	assert_int_equal(python_tick_calls, 0);

	/* Registration through the extracted production block arms the counter. */
	harness_python_register_tick(&script, (PyObject *)1);
	assert_int_equal(python_tick_scripts, 1);
	assert_ptr_equal(python_first_tick_script, &script);
	assert_ptr_equal(script.p_prev_next_tick, &python_first_tick_script);

	/* The registered callback now fires through the real list walk. */
	python_tick(NULL, 1.0f);
	assert_int_equal(python_tick_calls, 1);

	/* Removal through the extracted production block disarms it. */
	harness_python_unregister_tick(&script);
	assert_int_equal(python_tick_scripts, 0);
	assert_ptr_equal(python_first_tick_script, NULL);
	assert_ptr_equal(script.p_prev_next_tick, NULL);
	assert_ptr_equal(script.next_tick, NULL);

	/* Idle again: the fast path skips the tick entirely. */
	unsigned int locks_after_removal = python_lock_count;
	unsigned int calls_after_removal = python_tick_calls;
	python_tick(NULL, 1.0f);
	assert_int_equal(python_lock_count, locks_after_removal);
	assert_int_equal(python_tick_calls, calls_after_removal);

	/* Second registration re-arms counter and list. */
	harness_python_register_tick(&script, (PyObject *)1);
	assert_int_equal(python_tick_scripts, 1);
	assert_ptr_equal(python_first_tick_script, &script);
	python_tick(NULL, 1.0f);
	assert_int_equal(python_tick_calls, calls_after_removal + 1);
}

static void lua_timer_idle_to_registered_to_idle(void **state)
{
	(void)state;
	lua_timer_obj.next = NULL;
	lua_timer_obj.p_prev_next = NULL;
	lua_timer_obj.last_ts = 0;
	lua_timer_obj.interval = 0;

	/* Idle: fast path, no locks. */
	lua_tick(NULL, 1.0f);
	assert_int_equal(lua_lock_count, 0);

	/* Timer registration through the extracted production function. */
	lua_obs_timer_init(&lua_timer_obj);
	assert_int_equal(lua_timers, 1);
	assert_ptr_equal(lua_first_timer, &lua_timer_obj);

	/* The tick now processes the timer. */
	lua_cb.base.removed = false;
	timer_call_count = 0;
	lua_tick(NULL, 1.0f);
	assert_int_equal(timer_call_count, 1);

	/* Timer removal through the extracted production function. */
	lua_obs_timer_remove(&lua_timer_obj);
	assert_int_equal(lua_timers, 0);
	assert_ptr_equal(lua_first_timer, NULL);

	/* Idle again: the fast path skips the tick entirely. */
	unsigned int locks_after_removal = lua_lock_count;
	lua_tick(NULL, 1.0f);
	assert_int_equal(lua_lock_count, locks_after_removal);

	/* Second timer registration re-arms the counter. */
	lua_obs_timer_init(&lua_timer_obj);
	assert_int_equal(lua_timers, 1);
	assert_ptr_equal(lua_first_timer, &lua_timer_obj);
}

static void python_timer_idle_to_registered_to_idle(void **state)
{
	(void)state;
	python_timer_obj.next = NULL;
	python_timer_obj.p_prev_next = NULL;
	python_timer_obj.last_ts = 0;
	python_timer_obj.interval = 0;

	/* Idle: fast path, no locks. */
	python_tick(NULL, 1.0f);
	assert_int_equal(python_lock_count, 0);

	/* Timer registration through the extracted production function. */
	python_obs_timer_init(&python_timer_obj);
	assert_int_equal(python_timers, 1);
	assert_ptr_equal(python_first_timer, &python_timer_obj);

	/* The tick now processes the timer. */
	python_cb.base.removed = false;
	timer_call_count = 0;
	python_tick(NULL, 1.0f);
	assert_int_equal(timer_call_count, 1);

	/* Timer removal through the extracted production function. */
	python_obs_timer_remove(&python_timer_obj);
	assert_int_equal(python_timers, 0);
	assert_ptr_equal(python_first_timer, NULL);

	/* Idle again: the fast path skips the tick entirely. */
	unsigned int locks_after_removal = python_lock_count;
	python_tick(NULL, 1.0f);
	assert_int_equal(python_lock_count, locks_after_removal);

	/* Second timer registration re-arms the counter. */
	python_obs_timer_init(&python_timer_obj);
	assert_int_equal(python_timers, 1);
	assert_ptr_equal(python_first_timer, &python_timer_obj);
}

int main(void)
{
	/* Atomic doubles are only referenced by the fixed implementation and the
	 * extracted registration/removal blocks; keep them defined for a
	 * reproducible RED. */
	(void)lua_test_atomic_load;
	(void)python_test_atomic_load;
	(void)lua_test_atomic_inc;
	(void)lua_test_atomic_dec;
	(void)python_test_atomic_inc;
	(void)python_test_atomic_dec;
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(lua_idle_ticks_take_no_locks, setup, teardown),
		cmocka_unit_test_setup_teardown(python_idle_ticks_take_no_locks, setup, teardown),
		cmocka_unit_test_setup_teardown(lua_registered_tick_script_fires, setup, teardown),
		cmocka_unit_test_setup_teardown(python_registered_tick_script_fires, setup, teardown),
		cmocka_unit_test_setup_teardown(lua_registered_timer_fires, setup, teardown),
		cmocka_unit_test_setup_teardown(python_registered_timer_fires, setup, teardown),
		cmocka_unit_test_setup_teardown(lua_idle_to_registered_to_idle, setup, teardown),
		cmocka_unit_test_setup_teardown(python_idle_to_registered_to_idle, setup, teardown),
		cmocka_unit_test_setup_teardown(lua_timer_idle_to_registered_to_idle, setup, teardown),
		cmocka_unit_test_setup_teardown(python_timer_idle_to_registered_to_idle, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
