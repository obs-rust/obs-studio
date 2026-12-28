/* obs_add_tick_callback() called from a Python script (#7943), without Python.
 *
 * libobs calls the tick callbacks with its callback list lock held, and a
 * Python tick callback then waits for the GIL. So nothing may wait for the
 * list lock with the GIL held. The production bindings and
 * obs_scripting_unload() are extracted at configure time and compiled here
 * against doubles that check who holds the GIL and when a callback is freed.
 * test_python_tick_callback_add.c runs the same rules with a real script. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
#include <stdbool.h>
#include <string.h>

#define UNUSED_PARAMETER(x) ((void)(x))

/* ---- stand-ins for the scripting types ---- */

typedef struct py_object {
	int calls;
} PyObject;
typedef struct obs_script obs_script_t;
typedef struct dstr {
	int unused;
} dstr;

struct script_callback {
	struct script_callback *next;
	bool removed;
	obs_script_t *script;
};

struct python_obs_callback {
	struct script_callback base;
	PyObject *func;
};

struct obs_python_script {
	int unused;
};

/* ---- the GIL and Python ---- */

static int gil;
static struct python_obs_callback *remove_on_gil;
static struct obs_python_script the_script;
static struct obs_python_script *cur_python_script;
static struct python_obs_callback *cur_python_cb;
static PyObject func, none, *PyExc_RuntimeError;

static void remove_python_obs_callback(struct python_obs_callback *cb)
{
	assert_int_equal(gil, 1);
	cb->base.removed = true;
	cb->func = NULL;
}

#define lock_callback(cb)                                                \
	gil++;                                                           \
	if (remove_on_gil)                                               \
		remove_python_obs_callback(remove_on_gil);               \
	struct obs_python_script *__last_script = cur_python_script;     \
	struct python_obs_callback *__last_cb = cur_python_cb;           \
	cur_python_script = (struct obs_python_script *)cb->base.script; \
	cur_python_cb = cb
#define unlock_callback()                  \
	cur_python_cb = __last_cb;         \
	cur_python_script = __last_script; \
	gil--

#define PY_VERSION_HEX 0x03090000
#define Py_XDECREF(ptr) ((void)(ptr))
#define PyErr_SetString(type, text) ((void)(type))
#define PyFunction_Check(ptr) ((ptr) != NULL)
#define parse_args(args, format, out) ((*(out) = (args)) != NULL)
#define python_none() (&none)
#define py_error() ((void)0)
#define PyFloat_FromDouble(value) ((void)(value), &none)

static PyObject *PyObject_CallOneArg(PyObject *callable, PyObject *arg)
{
	assert_int_equal(gil, 1);
	assert_non_null(arg);
	assert_non_null(callable);
	callable->calls++;
	return NULL;
}

/* ---- the script's callbacks ---- */

static struct python_obs_callback callbacks[2];
static size_t num_callbacks;

static bool script_callback_removed(struct script_callback *cb)
{
	return cb->removed;
}

static struct python_obs_callback *add_python_obs_callback(struct obs_python_script *script, PyObject *py_cb)
{
	assert_true(num_callbacks < 2);
	struct python_obs_callback *cb = &callbacks[num_callbacks++];
	cb->base.script = (obs_script_t *)script;
	cb->func = py_cb;
	return cb;
}

static struct python_obs_callback *find_python_obs_callback(struct obs_python_script *script, PyObject *py_cb)
{
	UNUSED_PARAMETER(script);
	for (size_t i = 0; i < num_callbacks; i++) {
		if (callbacks[i].func == py_cb)
			return &callbacks[i];
	}
	return NULL;
}

/* ---- libobs' tick callback list ---- */

static int listed;
static int adds;
static struct python_obs_callback *remove_during_add;

static void obs_add_tick_callback(void (*tick)(void *param, float seconds), void *param)
{
	assert_non_null(tick);
	assert_ptr_equal(param, &callbacks[0]);
	/* waits for the graphics thread, which may be waiting for the GIL */
	assert_int_equal(gil, 0);
	if (remove_during_add) {
		gil++;
		remove_python_obs_callback(remove_during_add);
		gil--;
	}
	adds++;
	listed++;
}

static void obs_remove_tick_callback(void (*tick)(void *param, float seconds), void *param)
{
	assert_non_null(tick);
	assert_ptr_equal(param, &callbacks[0]);
	assert_int_equal(gil, 0);
	if (listed)
		listed--;
}

/* ---- the deferred call queue ---- */

static void (*deferred_call)(void *cb);
static void *deferred_cb;

static void defer_call_post(void (*call)(void *cb), void *cb)
{
	assert_null(deferred_call);
	deferred_call = call;
	deferred_cb = cb;
}

static void run_deferred(void)
{
	assert_non_null(deferred_call);
	assert_int_equal(gil, 0);
	deferred_call(deferred_cb);
	deferred_call = NULL;
}

#include "python-tick-add-under-test.h"

/* ---- obs_scripting_unload() ---- */

typedef int test_mutex_t;

static bool scripting_loaded;
static bool defer_call_exit;
static bool defer_thread_running;
static int freed_callbacks;
static test_mutex_t detach_mutex, defer_call_mutex, defer_call_semaphore, defer_call_thread;
static int defer_call_queue;
static struct script_callback *detached_callbacks;
static dstr file_filter;

static void just_free_script_callback(struct script_callback *cb)
{
	UNUSED_PARAMETER(cb);
	/* a deferred call may still use the callback */
	assert_false(defer_thread_running);
	freed_callbacks++;
}

static void test_join(void)
{
	assert_true(defer_call_exit);
	defer_thread_running = false;
}

#define dstr_free(str) ((void)(str))
#define deque_free(queue) ((void)(queue))
#define blog(level, format, count) ((void)(count))
#define os_sem_post(sem) ((void)(sem))
#define os_sem_destroy(sem) ((void)(sem))
#define pthread_mutex_lock(mutex) ((void)(mutex))
#define pthread_mutex_unlock(mutex) ((void)(mutex))
#define pthread_mutex_destroy(mutex) ((void)(mutex))
#define pthread_join(thread, ret) ((void)(thread), test_join())

#include "scripting-unload-under-test.h"

/* ---- tests ---- */

static int setup(void **state)
{
	UNUSED_PARAMETER(state);
	memset(callbacks, 0, sizeof(callbacks));
	num_callbacks = 0;
	func.calls = 0;
	gil = 0;
	listed = 0;
	adds = 0;
	remove_on_gil = NULL;
	remove_during_add = NULL;
	deferred_call = NULL;
	cur_python_cb = NULL;
	cur_python_script = &the_script;
	return 0;
}

/* A script calls its functions with the GIL held. */
static void script_adds(void)
{
	gil++;
	assert_ptr_equal(obs_python_add_tick_callback(NULL, &func), &none);
	gil--;
}

static void script_removes(void)
{
	gil++;
	assert_ptr_equal(obs_python_remove_tick_callback(NULL, &func), &none);
	gil--;
}

static void add_waits_for_the_list_without_the_gil(void **state)
{
	UNUSED_PARAMETER(state);
	script_adds();
	assert_int_equal(listed, 0);
	run_deferred();
	assert_int_equal(listed, 1);

	obs_python_tick_callback(&callbacks[0], 0.0f);
	assert_int_equal(func.calls, 1);
	assert_int_equal(gil, 0);
}

static void callback_removed_before_the_deferred_add_is_not_added(void **state)
{
	UNUSED_PARAMETER(state);
	script_adds();
	script_removes();
	run_deferred();
	assert_int_equal(adds, 0);
	assert_int_equal(listed, 0);
	assert_int_equal(func.calls, 0);
}

/* The removal can also come after the deferred call has looked. */
static void callback_removed_during_the_deferred_add_is_taken_out(void **state)
{
	UNUSED_PARAMETER(state);
	script_adds();
	remove_during_add = &callbacks[0];
	run_deferred();
	assert_int_equal(listed, 0);
}

static void callback_removed_while_it_waits_for_the_gil_is_not_called(void **state)
{
	UNUSED_PARAMETER(state);
	script_adds();
	run_deferred();
	remove_on_gil = &callbacks[0];
	obs_python_tick_callback(&callbacks[0], 0.0f);
	remove_on_gil = NULL;
	assert_int_equal(func.calls, 0);
	assert_int_equal(gil, 0);
	assert_ptr_equal(cur_python_script, &the_script);
	assert_null(cur_python_cb);

	/* the next tick takes it out of the list */
	obs_python_tick_callback(&callbacks[0], 0.0f);
	assert_int_equal(listed, 0);
}

static void unload_frees_callbacks_after_the_deferred_calls(void **state)
{
	UNUSED_PARAMETER(state);
	callbacks[0].base.next = &callbacks[1].base;
	detached_callbacks = &callbacks[0].base;
	scripting_loaded = true;
	defer_thread_running = true;
	defer_call_exit = false;
	freed_callbacks = 0;
	obs_scripting_unload();
	assert_int_equal(freed_callbacks, 2);
	assert_false(defer_thread_running);
	assert_false(scripting_loaded);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup(add_waits_for_the_list_without_the_gil, setup),
		cmocka_unit_test_setup(callback_removed_before_the_deferred_add_is_not_added, setup),
		cmocka_unit_test_setup(callback_removed_during_the_deferred_add_is_taken_out, setup),
		cmocka_unit_test_setup(callback_removed_while_it_waits_for_the_gil_is_not_called, setup),
		cmocka_unit_test_setup(unload_frees_callbacks_after_the_deferred_calls, setup),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
