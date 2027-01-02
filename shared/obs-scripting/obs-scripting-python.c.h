/******************************************************************************
    Copyright (C) 2015 by Andrew Skinner <obs@theandyroid.com>
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "shared/obs-scripting/build/obs-scripting-python.pch.h"

/* ========================================================================= */

// #define DEBUG_PYTHON_STARTUP

#if RUNTIME_LINK
static wchar_t home_path[1024] = {0};
static python_version_t python_version = {0};
#endif

DARRAY(char *) python_paths;
static bool python_loaded = false;
static bool mutexes_loaded = false;

static pthread_mutex_t tick_mutex;
static struct obs_python_script *first_tick_script = NULL;
/* #7458: live counts of tick scripts and timers, so an idle tick can return
 * without taking tick_mutex/timer_mutex. Maintained under the same mutexes
 * that guard the lists they count. */
static volatile long tick_scripts = 0;

static PyObject *py_obspython = NULL;
THREAD_LOCAL struct obs_python_script *cur_python_script = NULL;
THREAD_LOCAL struct python_obs_callback *cur_python_cb = NULL;

/* -------------------------------------------- */

/* SWIG_TypeQuery is an O(n) string scan over the generated type table, and the
 * typed helpers run it on every object wrap/unwrap. Python runs on a single
 * module-lifetime interpreter, so resolve each type once and reuse the
 * swig_type_info pointer; obs_python_unload resets the cache when the
 * interpreter finalizes. Callers hold the GIL, so no lock is needed, and the
 * cached type names are string literals from the libobs_to_py/py_to_libobs
 * macros, so they outlive the cache. */
#define PY_SWIG_TYPE_CACHE_SIZE 64

struct py_swig_type_cache_entry {
	const char *type;
	swig_type_info *info;
};

static struct py_swig_type_cache_entry python_swig_cache[PY_SWIG_TYPE_CACHE_SIZE];
static size_t python_swig_cache_num = 0;

static swig_type_info *py_query_type(const char *type)
{
	for (size_t i = 0; i < python_swig_cache_num; i++) {
		if (strcmp(python_swig_cache[i].type, type) == 0)
			return python_swig_cache[i].info;
	}

	swig_type_info *info = SWIG_TypeQuery(type);

	if (info != NULL && python_swig_cache_num < PY_SWIG_TYPE_CACHE_SIZE) {
		python_swig_cache[python_swig_cache_num].type = type;
		python_swig_cache[python_swig_cache_num].info = info;
		python_swig_cache_num++;
	}

	return info;
}

bool py_to_libobs_(const char *type, PyObject *py_in, void *libobs_out, const char *id, const char *func, int line)
{
	swig_type_info *info = py_query_type(type);
	if (info == NULL) {
		warn("%s:%d: SWIG could not find type: %s%s%s", func, line, id ? id : "", id ? "::" : "", type);
		return false;
	}

	int ret = SWIG_ConvertPtr(py_in, libobs_out, info, 0);
	if (!SWIG_IsOK(ret)) {
		warn("%s:%d: SWIG failed to convert python object to obs "
		     "object: %s%s%s",
		     func, line, id ? id : "", id ? "::" : "", type);
		return false;
	}

	return true;
}

bool libobs_to_py_(const char *type, void *libobs_in, bool ownership, PyObject **py_out, const char *id,
		   const char *func, int line)
{
	swig_type_info *info = py_query_type(type);
	if (info == NULL) {
		warn("%s:%d: SWIG could not find type: %s%s%s", func, line, id ? id : "", id ? "::" : "", type);
		return false;
	}

	*py_out = SWIG_NewPointerObj(libobs_in, info, (int)ownership);
	if (*py_out == Py_None) {
		warn("%s:%d: SWIG failed to convert obs object to python "
		     "object: %s%s%s",
		     func, line, id ? id : "", id ? "::" : "", type);
		return false;
	}

	return true;
}

#define libobs_to_py(type, obs_obj, ownership, py_obj) \
	libobs_to_py_(#type " *", obs_obj, ownership, py_obj, NULL, __func__, __LINE__)
#define py_to_libobs(type, py_obj, libobs_out) py_to_libobs_(#type " *", py_obj, libobs_out, NULL, __func__, __LINE__)

void py_release_source(void *source)
{
	obs_source_release(source);
}

static void release_sceneitem(void *item)
{
	obs_sceneitem_release(item);
}

PyObject *py_take_list_(const char *type, void *const *objects, size_t num, void (*release)(void *object))
{
	DARRAY(void *) unused;
	da_init(unused);

	PyObject *list = PyList_New(0);
	for (size_t i = 0; i < num && list; i++) {
		PyObject *py_object = NULL;

		if (!libobs_to_py_(type, objects[i], false, &py_object, NULL, __func__, __LINE__)) {
			da_push_back(unused, &objects[i]);
		} else if (!py_object || PyList_Append(list, py_object) != 0) {
			Py_DECREF(list);
			list = NULL;
		}
		Py_XDECREF(py_object);
	}

	/* The last reference destroys the object, which can wait and call back.
	 * A callback on this thread must not find our exception. */
	if (!list || unused.num) {
		void *const *released = list ? unused.array : objects;
		size_t count = list ? unused.num : num;

		PyObject *error, *value, *traceback;
		PyErr_Fetch(&error, &value, &traceback);
		release_python();
		for (size_t i = 0; i < count; i++)
			release(released[i]);
		reacquire_python();
		PyErr_Restore(error, value, traceback);
	}

	da_free(unused);
	return list;
}

/* While this waits for the GIL, the callback can be removed and its script
 * freed. So check script_callback_removed() after it, before anything that can
 * hand the GIL over. */
#define lock_callback(cb)               \
	lock_python();                  \
	struct python_call python_call; \
	enter_python_call(&python_call, python_obs_callback_script(cb), cb)
#define unlock_callback()                \
	leave_python_call(&python_call); \
	unlock_python()

/* ========================================================================= */

static struct python_call *first_python_call = NULL;

void enter_python_call(struct python_call *call, struct obs_python_script *script, struct python_obs_callback *cb)
{
	call->script = script;
	call->cb = cb;
	call->last_script = cur_python_script;
	call->last_cb = cur_python_cb;
	call->cur_script = &cur_python_script;
	call->cur_cb = &cur_python_cb;
	call->next = first_python_call;
	call->p_prev_next = &first_python_call;
	if (call->next)
		call->next->p_prev_next = &call->next;
	first_python_call = call;
	cur_python_script = script;
	cur_python_cb = cb;
}

void leave_python_call(struct python_call *call)
{
	cur_python_cb = call->last_cb;
	cur_python_script = call->last_script;
	if (call->next)
		call->next->p_prev_next = call->p_prev_next;
	*call->p_prev_next = call->next;
}

static inline void forget_callback_of(struct python_obs_callback **cb, struct obs_python_script *script)
{
	if (*cb && python_obs_callback_script(*cb) == script)
		*cb = NULL;
}

/* Before the script can be freed, with the GIL held: calls to it may still run
 * on other threads, and it may have added callbacks since the others were
 * removed. */
static void forget_python_script(struct obs_python_script *script)
{
	while (script->first_callback)
		remove_script_callback(script->first_callback);

	for (struct python_call *call = first_python_call; call; call = call->next) {
		if (call->script == script)
			call->script = NULL;
		if (call->last_script == script)
			call->last_script = NULL;
		if (*call->cur_script == script)
			*call->cur_script = NULL;
		forget_callback_of(&call->cb, script);
		forget_callback_of(&call->last_cb, script);
		forget_callback_of(call->cur_cb, script);
	}
}

/* Borrowed. While the script's file is imported, only sys.modules has it. */
static PyObject *python_script_globals(struct obs_python_script *script)
{
	PyObject *module = script->module;
	if (!module) {
		PyObject *modules = PySys_GetObject("modules");
		module = modules ? PyDict_GetItemString(modules, script->name.array) : NULL;
	}
	return module ? PyModule_GetDict(module) : NULL;
}

/* For a thread without a current script. If it is in a call, the script of that
 * call was unloaded: return that call, never an outer one of another script.
 * Else a script started the thread: the running call of the script whose code,
 * or a module it called, is on the thread's stack. A script may wait for its
 * thread in such a call. Never a script that is not in a call. */
static struct python_call *find_python_call(void)
{
	struct python_call *call = first_python_call;
	while (call && call->cur_script != &cur_python_script)
		call = call->next;
	if (call)
		return call;

	PyObject *frame = (PyObject *)PyEval_GetFrame();

	Py_XINCREF(frame);
	while (frame && frame != Py_None) {
		PyObject *globals = PyObject_GetAttrString(frame, "f_globals");
		call = globals ? first_python_call : NULL;
		while (call && (!call->script || python_script_globals(call->script) != globals))
			call = call->next;
		Py_XDECREF(globals);
		PyErr_Clear();
		if (call)
			break;

		PyObject *back = PyObject_GetAttrString(frame, "f_back");
		Py_DECREF(frame);
		frame = back;
	}
	Py_XDECREF(frame);
	PyErr_Clear();
	return call;
}

struct obs_python_script *active_python_script(const char *function)
{
	struct python_call *call = cur_python_script ? NULL : find_python_call();
	struct obs_python_script *script = call ? call->script : cur_python_script;

	if (!script) {
		struct dstr message = {0};
		dstr_printf(&message,
			    "%s() needs an active script: call it while OBS runs a function of the script, "
			    "not later from a thread that the script started",
			    function);
		PyErr_SetString(PyExc_RuntimeError, message.array);
		dstr_free(&message);
	}
	return script;
}

void add_functions_to_py_module(PyObject *module, PyMethodDef *method_list)
{
	PyObject *dict = PyModule_GetDict(module);
	PyObject *name = PyModule_GetNameObject(module);
	if (!dict || !name) {
		return;
	}
	for (PyMethodDef *ml = method_list; ml->ml_name != NULL; ml++) {
		PyObject *func = PyCFunction_NewEx(ml, module, name);
		if (!func) {
			continue;
		}
		PyDict_SetItemString(dict, ml->ml_name, func);
		Py_DECREF(func);
	}
	Py_DECREF(name);
}

/* -------------------------------------------- */

static PyObject *py_get_current_script_path(PyObject *self, PyObject *args)
{
	PyObject *dir;

	UNUSED_PARAMETER(args);

	dir = PyDict_GetItemString(PyModule_GetDict(self), "__script_dir__");
	Py_XINCREF(dir);
	return dir;
}

static void get_defaults(struct obs_python_script *data, PyObject *get_defs)
{
	PyObject *py_settings;
	if (!libobs_to_py(obs_data_t, data->base.settings, false, &py_settings))
		return;

	PyObject *args = Py_BuildValue("(O)", py_settings);
	PyObject *py_ret = PyObject_CallObject(get_defs, args);
	py_error();
	Py_XDECREF(py_ret);
	Py_XDECREF(args);
	Py_XDECREF(py_settings);
}

/* script_tick() as a call of the script, for find_python_call(). Workaround:
 * python_tick() should do this itself, but test_scripting_idle_ticks.c and
 * test_scripting_python_tick_cleanup.c compile it without struct python_call.
 * Remove this when those tests go (#7946). */
static PyObject *call_script_tick(PyObject *self, PyObject *seconds)
{
	struct obs_python_script *data = PyCapsule_GetPointer(self, NULL);
	struct python_call call;

	enter_python_call(&call, data, cur_python_cb);
#if PY_VERSION_HEX >= 0x03090000 && !RUNTIME_LINK
	PyObject *py_ret = PyObject_CallOneArg(data->script_tick, seconds);
#else
	PyObject *args = Py_BuildValue("(O)", seconds);
	PyObject *py_ret = args ? PyObject_CallObject(data->script_tick, args) : NULL;
	Py_XDECREF(args);
#endif
	leave_python_call(&call);
	return py_ret;
}

static bool load_python_script(struct obs_python_script *data)
{
	PyObject *py_file = NULL;
	PyObject *py_module = NULL;
	PyObject *py_success = NULL;
	PyObject *py_tick = NULL;
	PyObject *py_load = NULL;
	PyObject *py_defaults = NULL;
	bool success = false;
	int ret;

	struct python_call call;
	enter_python_call(&call, data, cur_python_cb);

	if (!data->module) {
		py_file = PyUnicode_FromString(data->name.array);
		py_module = PyImport_Import(py_file);
	} else {
		py_module = PyImport_ReloadModule(data->module);
	}

	if (!py_module) {
		py_error();
		goto fail;
	}

	Py_XINCREF(py_obspython);
	ret = PyModule_AddObject(py_module, "obspython", py_obspython);
	if (py_error() || ret != 0)
		goto fail;

	ret = PyModule_AddStringConstant(py_module, "__script_dir__", data->dir.array);
	if (py_error() || ret != 0)
		goto fail;

	PyObject *py_data = PyCapsule_New(data, NULL, NULL);
	ret = PyModule_AddObject(py_module, "__script_data__", py_data);
	if (py_error() || ret != 0)
		goto fail;

	static PyMethodDef global_funcs[] = {{"script_path", py_get_current_script_path, METH_NOARGS,
					      "Gets the script path"},
					     {0}};

	add_functions_to_py_module(py_module, global_funcs);

	data->update = PyObject_GetAttrString(py_module, "script_update");
	if (!data->update)
		PyErr_Clear();

	data->save = PyObject_GetAttrString(py_module, "script_save");
	if (!data->save)
		PyErr_Clear();

	data->get_properties = PyObject_GetAttrString(py_module, "script_properties");
	if (!data->get_properties)
		PyErr_Clear();

	PyObject *func = PyObject_GetAttrString(py_module, "script_defaults");
	if (func) {
		get_defaults(data, func);
		Py_DECREF(func);
	} else {
		PyErr_Clear();
	}

	func = PyObject_GetAttrString(py_module, "script_description");
	if (func) {
		PyObject *py_ret = PyObject_CallObject(func, NULL);
		py_error();
		PyObject *py_desc = PyUnicode_AsUTF8String(py_ret);
		if (py_desc) {
			const char *desc = PyBytes_AS_STRING(py_desc);
			if (desc)
				dstr_copy(&data->base.desc, desc);
			Py_DECREF(py_desc);
		}
		Py_XDECREF(py_ret);
		Py_DECREF(func);
	} else {
		PyErr_Clear();
	}

	data->script_tick = PyObject_GetAttrString(py_module, "script_tick");
	if (data->script_tick) {
		static PyMethodDef tick_func = {"script_tick", call_script_tick, METH_O, NULL};
		PyObject *py_script = PyCapsule_New(data, NULL, NULL);
		py_tick = py_script ? PyCFunction_NewEx(&tick_func, py_script, NULL) : NULL;
		Py_XDECREF(py_script);
	}
	PyErr_Clear();

	py_load = PyObject_GetAttrString(py_module, "script_load");
	if (py_load) {
		PyObject *py_s = NULL;
		if (libobs_to_py(obs_data_t, data->base.settings, false, &py_s)) {
			PyObject *args = Py_BuildValue("(O)", py_s);
			PyObject *py_ret = PyObject_CallObject(py_load, args);
			py_error();
			Py_XDECREF(py_ret);
			Py_XDECREF(args);
		}
		Py_XDECREF(py_s);
	} else {
		PyErr_Clear();
	}

	if (data->module)
		Py_XDECREF(data->module);
	data->module = py_module;
	py_module = NULL;

	/* After script_load(), so that the first script_tick() finds what it set
	 * up, as in Lua. */
	if (py_tick) {
		/* #7946: python_tick() keeps tick_mutex while it runs the scripts,
		 * which need the GIL to get on. So never wait for it with the GIL. */
		PyThreadState *thread_state = PyEval_SaveThread();
		pthread_mutex_lock(&tick_mutex);

		struct obs_python_script *next = first_tick_script;
		data->next_tick = next;
		data->p_prev_next_tick = &first_tick_script;
		if (next)
			next->p_prev_next_tick = &data->next_tick;
		first_tick_script = data;
		os_atomic_inc_long(&tick_scripts);

		data->tick = py_tick;
		py_tick = NULL;

		pthread_mutex_unlock(&tick_mutex);
		PyEval_RestoreThread(thread_state);
	}

	success = true;

fail:
	Py_XDECREF(py_load);
	Py_XDECREF(py_tick);
	Py_XDECREF(py_defaults);
	Py_XDECREF(py_success);
	Py_XDECREF(py_file);
	if (!success)
		Py_XDECREF(py_module);
	leave_python_call(&call);
	return success;
}

static void unload_python_script(struct obs_python_script *data)
{
	PyObject *py_module = data->module;
	PyObject *py_func = NULL;
	PyObject *py_ret = NULL;

	struct python_call call;
	enter_python_call(&call, data, cur_python_cb);

	py_func = PyObject_GetAttrString(py_module, "script_unload");
	if (PyErr_Occurred() || !py_func) {
		PyErr_Clear();
		goto fail;
	}

	py_ret = PyObject_CallObject(py_func, NULL);
	if (py_error())
		goto fail;

fail:
	Py_XDECREF(py_ret);
	Py_XDECREF(py_func);

	leave_python_call(&call);
}

static void add_to_python_path(const char *path)
{
	PyObject *py_path_str = NULL;
	PyObject *py_path = NULL;
	int ret;

	if (!path || !*path)
		return;

	for (size_t i = 0; i < python_paths.num; i++) {
		const char *python_path = python_paths.array[i];
		if (strcmp(path, python_path) == 0)
			return;
	}

	ret = PyRun_SimpleString("import sys");
	if (py_error() || ret != 0)
		goto fail;

	/* borrowed reference here */
	py_path = PySys_GetObject("path");
	if (py_error() || !py_path)
		goto fail;

	py_path_str = PyUnicode_FromString(path);
	ret = PyList_Append(py_path, py_path_str);
	if (py_error() || ret != 0)
		goto fail;

	char *new_path = bstrdup(path);
	da_push_back(python_paths, &new_path);

fail:
	Py_XDECREF(py_path_str);
}

/* -------------------------------------------- */

struct python_obs_timer {
	struct python_obs_timer *next;
	struct python_obs_timer **p_prev_next;

	uint64_t last_ts;
	uint64_t interval;
};

static pthread_mutex_t timer_mutex;
static struct python_obs_timer *first_timer = NULL;
static volatile long timers = 0;

static inline void python_obs_timer_init(struct python_obs_timer *timer)
{
	pthread_mutex_lock(&timer_mutex);

	struct python_obs_timer *next = first_timer;
	timer->next = next;
	timer->p_prev_next = &first_timer;
	if (next)
		next->p_prev_next = &timer->next;
	first_timer = timer;
	os_atomic_inc_long(&timers);

	pthread_mutex_unlock(&timer_mutex);
}

static inline void python_obs_timer_remove(struct python_obs_timer *timer)
{
	struct python_obs_timer *next = timer->next;
	if (next)
		next->p_prev_next = timer->p_prev_next;
	*timer->p_prev_next = timer->next;
	os_atomic_dec_long(&timers);
}

static inline struct python_obs_callback *python_obs_timer_cb(struct python_obs_timer *timer)
{
	return &((struct python_obs_callback *)timer)[-1];
}

static PyObject *timer_remove(PyObject *self, PyObject *args)
{
	PyObject *py_cb;

	UNUSED_PARAMETER(self);

	if (!parse_args(args, "O", &py_cb))
		return python_none();

	struct obs_python_script *script = active_python_script("timer_remove");
	if (!script)
		return NULL;

	struct python_obs_callback *cb = find_python_obs_callback(script, py_cb);
	if (cb)
		remove_python_obs_callback(cb);
	return python_none();
}

static void timer_call(struct script_callback *p_cb)
{
	struct python_obs_callback *cb = (struct python_obs_callback *)p_cb;

	if (script_callback_removed(p_cb))
		return;

	lock_callback(cb);

	/* #7458: the python_tick timer loop no longer holds the outer GIL, so a
	 * script unload can mark this callback removed while we wait to acquire
	 * the GIL. Recheck under the GIL before dispatch and restore the
	 * callback state if it was removed while we waited. */
	if (script_callback_removed(p_cb)) {
		unlock_callback();
		return;
	}

	PyObject *py_ret = PyObject_CallObject(cb->func, NULL);
	py_error();
	Py_XDECREF(py_ret);
	unlock_callback();
}

static void defer_timer_init(void *p_cb)
{
	struct python_obs_callback *cb = p_cb;
	struct python_obs_timer *timer = python_obs_callback_extra_data(cb);
	python_obs_timer_init(timer);
}

static PyObject *timer_add(PyObject *self, PyObject *args)
{
	PyObject *py_cb;
	int ms;

	UNUSED_PARAMETER(self);

	if (!parse_args(args, "Oi", &py_cb, &ms))
		return python_none();

	struct obs_python_script *script = active_python_script("timer_add");
	if (!script)
		return NULL;

	struct python_obs_callback *cb = add_python_obs_callback_extra(script, py_cb, sizeof(struct python_obs_timer));
	struct python_obs_timer *timer = python_obs_callback_extra_data(cb);

	timer->interval = (uint64_t)ms * UINT64_C(1000000);
	timer->last_ts = obs_get_video_frame_time();

	defer_call_post(defer_timer_init, cb);
	return python_none();
}

/* -------------------------------------------- */

static void obs_python_tick_callback(void *priv, float seconds)
{
	struct python_obs_callback *cb = priv;

	if (script_callback_removed(&cb->base)) {
		obs_remove_tick_callback(obs_python_tick_callback, cb);
		return;
	}

	lock_callback(cb);

	/* #7943: the script can remove this callback, which drops its function,
	 * while we wait for the GIL. The next tick takes it out of the list. */
	if (script_callback_removed(&cb->base)) {
		unlock_callback();
		return;
	}

#if PY_VERSION_HEX >= 0x03090000 && !RUNTIME_LINK
	PyObject *arg = PyFloat_FromDouble((double)seconds);
	PyObject *py_ret = arg ? PyObject_CallOneArg(cb->func, arg) : NULL;
#else
	/* Runtime-linked builds only import the tuple-based call API. */
	PyObject *arg = Py_BuildValue("(f)", (double)seconds);
	PyObject *py_ret = arg ? PyObject_CallObject(cb->func, arg) : NULL;
#endif
	py_error();
	Py_XDECREF(py_ret);
	Py_XDECREF(arg);

	unlock_callback();
}

static PyObject *obs_python_remove_tick_callback(PyObject *self, PyObject *args)
{
	struct obs_python_script *script = cur_python_script;
	PyObject *py_cb = NULL;

	/* call_with_script() sets the script. The text is active_python_script()'s. */
	if (!script) {
		PyErr_SetString(PyExc_RuntimeError,
				"obs_remove_tick_callback() needs an active script: call it while OBS runs a function "
				"of the script, not later from a thread that the script started");
		return NULL;
	}

	UNUSED_PARAMETER(self);

	if (!parse_args(args, "O", &py_cb))
		return python_none();
	if (!py_cb || !PyFunction_Check(py_cb))
		return python_none();

	struct python_obs_callback *cb = find_python_obs_callback(script, py_cb);
	if (cb)
		remove_python_obs_callback(cb);
	return python_none();
}

/* #7943: libobs calls the tick callbacks with its callback list locked, and
 * ours then wait for the GIL. So wait for that lock on the deferred-call
 * thread, without the GIL. The script can remove the callback before this
 * runs, or during the add. */
static void defer_add_tick(void *p_cb)
{
	struct python_obs_callback *cb = p_cb;

	if (script_callback_removed(&cb->base))
		return;

	obs_add_tick_callback(obs_python_tick_callback, cb);
	if (script_callback_removed(&cb->base))
		obs_remove_tick_callback(obs_python_tick_callback, cb);
}

static PyObject *obs_python_add_tick_callback(PyObject *self, PyObject *args)
{
	struct obs_python_script *script = cur_python_script;
	PyObject *py_cb = NULL;

	/* call_with_script() sets the script. The text is active_python_script()'s. */
	if (!script) {
		PyErr_SetString(PyExc_RuntimeError,
				"obs_add_tick_callback() needs an active script: call it while OBS runs a function "
				"of the script, not later from a thread that the script started");
		return NULL;
	}

	UNUSED_PARAMETER(self);

	if (!parse_args(args, "O", &py_cb))
		return python_none();
	if (!py_cb || !PyFunction_Check(py_cb))
		return python_none();

	struct python_obs_callback *cb = add_python_obs_callback(script, py_cb);
	defer_call_post(defer_add_tick, cb);
	return python_none();
}

/* -------------------------------------------- */

static void calldata_signal_callback(void *priv, calldata_t *cd)
{
	struct python_obs_callback *cb = priv;

	script_signal_called((struct script_signal_link *)&cb[1]);

	/* It stays connected until its disconnect (#7947). */
	if (script_callback_removed(&cb->base))
		return;

	lock_callback(cb);
	if (script_callback_removed(&cb->base)) {
		unlock_callback();
		return;
	}

	PyObject *py_cd;

	if (libobs_to_py(calldata_t, cd, false, &py_cd)) {
		PyObject *args = Py_BuildValue("(O)", py_cd);
		PyObject *py_ret = PyObject_CallObject(cb->func, args);
		py_error();
		Py_XDECREF(py_ret);
		Py_XDECREF(args);
		Py_XDECREF(py_cd);
	}

	unlock_callback();
}

static PyObject *obs_python_signal_handler_disconnect(PyObject *self, PyObject *args)
{
	PyObject *py_sh = NULL;
	PyObject *py_cb = NULL;
	const char *signal;

	UNUSED_PARAMETER(self);

	signal_handler_t *handler;

	if (!parse_args(args, "OsO", &py_sh, &signal, &py_cb))
		return python_none();

	if (!py_to_libobs(signal_handler_t, py_sh, &handler))
		return python_none();
	if (!py_cb || !PyFunction_Check(py_cb))
		return python_none();

	struct obs_python_script *script = active_python_script("signal_handler_disconnect");
	if (!script)
		return NULL;

	struct python_obs_callback *cb = find_python_obs_callback(script, py_cb);
	while (cb) {
		signal_handler_t *cb_handler = calldata_ptr(&cb->base.extra, "handler");
		const char *cb_signal = calldata_string(&cb->base.extra, "signal");

		if (cb_signal && strcmp(signal, cb_signal) == 0 && handler == cb_handler)
			break;

		cb = find_next_python_obs_callback(script, cb, py_cb);
	}

	if (cb)
		remove_python_obs_callback(cb);
	return python_none();
}

/* #7946: a callback is handed to libobs without the GIL, so its script can be
 * unloaded, or remove it, before that call is back. Until then it has this
 * on_remove, which does nothing: there may be nothing to undo yet.
 * finish_registration() then sets the real one and, if the callback was removed
 * meanwhile, runs it. Both need the GIL, as every removal does, so none is
 * missed.
 *
 * If obs_scripting_unload() finalizes Python first, the call never gets the GIL
 * back. libobs may then have the callback, and it is left allocated. */
static void on_remove_unfinished(void *p_cb)
{
	UNUSED_PARAMETER(p_cb);
}

/* An unload marks the callbacks as removed before it removes them, and gives up
 * the GIL in between. So on_remove can run twice, here and in
 * remove_script_callback(), and has to allow that. */
static void finish_registration(struct python_obs_callback *cb, void (*on_remove)(void *p_cb))
{
	cb->base.on_remove = on_remove;
	if (script_callback_removed(&cb->base))
		on_remove(cb);
}

static inline struct script_signal_link *python_signal_link(struct python_obs_callback *cb)
{
	return (struct script_signal_link *)&cb[1];
}

/* Waits for a call in progress on another thread, which holds the signal. */
static void defer_disconnect(void *p_cb)
{
	struct python_obs_callback *cb = p_cb;
	struct script_signal_link *link = python_signal_link(cb);

	if (!script_signal_holds_ref(link))
		return;
	link->connected = false;

	signal_handler_t *handler = calldata_ptr(&cb->base.extra, "handler");
	const char *signal = calldata_string(&cb->base.extra, "signal");
	signal_handler_disconnect(handler, signal, calldata_signal_callback, cb);
}

static void on_remove_signal(void *p_cb)
{
	defer_call_post(defer_disconnect, p_cb);
}

static PyObject *obs_python_signal_handler_connect(PyObject *self, PyObject *args)
{
	PyObject *py_sh = NULL;
	PyObject *py_cb = NULL;
	const char *signal;

	UNUSED_PARAMETER(self);

	signal_handler_t *handler;

	if (!parse_args(args, "OsO", &py_sh, &signal, &py_cb))
		return python_none();
	if (!py_to_libobs(signal_handler_t, py_sh, &handler))
		return python_none();
	if (!py_cb || !PyFunction_Check(py_cb))
		return python_none();

	struct obs_python_script *script = active_python_script("signal_handler_connect");
	if (!script)
		return NULL;

	struct python_obs_callback *cb =
		add_python_obs_callback_extra(script, py_cb, sizeof(struct script_signal_link));
	calldata_set_ptr(&cb->base.extra, "handler", handler);
	calldata_set_string(&cb->base.extra, "signal", signal);

	/* Only the callback is safe to use from here on, not the script. */
	cb->base.on_remove = on_remove_unfinished;
	release_python();
	signal_handler_connect_ref(handler, signal, calldata_signal_callback, cb);
	reacquire_python();
	python_signal_link(cb)->connected = true;
	finish_registration(cb, on_remove_signal);
	return python_none();
}

/* -------------------------------------------- */

static void calldata_signal_callback_global(void *priv, const char *signal, calldata_t *cd)
{
	struct python_obs_callback *cb = priv;

	if (script_callback_removed(&cb->base)) {
		signal_handler_remove_current();
		return;
	}

	lock_callback(cb);
	if (script_callback_removed(&cb->base)) {
		unlock_callback();
		return;
	}

	PyObject *py_cd;

	if (libobs_to_py(calldata_t, cd, false, &py_cd)) {
		PyObject *args = Py_BuildValue("(sO)", signal, py_cd);
		PyObject *py_ret = PyObject_CallObject(cb->func, args);
		py_error();
		Py_XDECREF(py_ret);
		Py_XDECREF(args);
		Py_XDECREF(py_cd);
	}

	unlock_callback();
}

static PyObject *obs_python_signal_handler_disconnect_global(PyObject *self, PyObject *args)
{
	PyObject *py_sh = NULL;
	PyObject *py_cb = NULL;

	UNUSED_PARAMETER(self);

	signal_handler_t *handler;

	if (!parse_args(args, "OO", &py_sh, &py_cb))
		return python_none();

	if (!py_to_libobs(signal_handler_t, py_sh, &handler))
		return python_none();
	if (!py_cb || !PyFunction_Check(py_cb))
		return python_none();

	struct obs_python_script *script = active_python_script("signal_handler_disconnect_global");
	if (!script)
		return NULL;

	struct python_obs_callback *cb = find_python_obs_callback(script, py_cb);
	while (cb) {
		signal_handler_t *cb_handler = calldata_ptr(&cb->base.extra, "handler");

		if (handler == cb_handler)
			break;

		cb = find_next_python_obs_callback(script, cb, py_cb);
	}

	if (cb)
		remove_python_obs_callback(cb);
	return python_none();
}

/* Only for the core signal handler, which outlives scripting (#7947). */
static void defer_disconnect_global(void *p_cb)
{
	struct python_obs_callback *cb = p_cb;
	struct script_signal_link *link = python_signal_link(cb);

	if (!link->connected)
		return;
	link->connected = false;

	signal_handler_t *handler = calldata_ptr(&cb->base.extra, "handler");
	signal_handler_disconnect_global(handler, calldata_signal_callback_global, cb);
}

static void on_remove_signal_global(void *p_cb)
{
	defer_call_post(defer_disconnect_global, p_cb);
}

/* Marks a global callback on any other handler: it is not disconnected. */
static void on_remove_signal_unowned(void *p_cb)
{
	UNUSED_PARAMETER(p_cb);
}

static PyObject *obs_python_signal_handler_connect_global(PyObject *self, PyObject *args)
{
	PyObject *py_sh = NULL;
	PyObject *py_cb = NULL;

	UNUSED_PARAMETER(self);

	signal_handler_t *handler;

	if (!parse_args(args, "OO", &py_sh, &py_cb))
		return python_none();

	if (!py_to_libobs(signal_handler_t, py_sh, &handler))
		return python_none();
	if (!py_cb || !PyFunction_Check(py_cb))
		return python_none();

	struct obs_python_script *script = active_python_script("signal_handler_connect_global");
	if (!script)
		return NULL;

	struct python_obs_callback *cb =
		add_python_obs_callback_extra(script, py_cb, sizeof(struct script_signal_link));
	calldata_set_ptr(&cb->base.extra, "handler", handler);

	/* Only the callback is safe to use from here on, not the script. */
	cb->base.on_remove = on_remove_unfinished;
	release_python();
	signal_handler_connect_global(handler, calldata_signal_callback_global, cb);
	reacquire_python();
	python_signal_link(cb)->connected = true;

	/* Global callbacks have no reference on their handler. Only the core
	 * handler is known to outlive scripting; on any other, a callback that
	 * libobs may still call is left allocated at the unload (#7947). */
	if (handler == obs_get_signal_handler())
		finish_registration(cb, on_remove_signal_global);
	else
		finish_registration(cb, on_remove_signal_unowned);
	return python_none();
}

/* -------------------------------------------- */

static void defer_hotkey_unregister(void *p_cb)
{
	obs_hotkey_unregister((obs_hotkey_id)(uintptr_t)p_cb);
}

static void on_remove_hotkey(void *p_cb)
{
	struct python_obs_callback *cb = p_cb;
	long long id;

	if (!calldata_get_int(&cb->base.extra, "id", &id) || (obs_hotkey_id)id == OBS_INVALID_HOTKEY_ID)
		return;
	/* It can run twice (finish_registration()), so forget the id, which is all
	 * that a hotkey's callback keeps here. */
	calldata_clear(&cb->base.extra);
	defer_call_post(defer_hotkey_unregister, (void *)(uintptr_t)id);
}

static void hotkey_pressed(void *p_cb, bool pressed)
{
	struct python_obs_callback *cb = p_cb;

	if (script_callback_removed(&cb->base))
		return;

	lock_callback(cb);
	if (script_callback_removed(&cb->base)) {
		unlock_callback();
		return;
	}

	PyObject *py_pressed = PyBool_FromLong(pressed);
	PyObject *args = Py_BuildValue("(O)", py_pressed);
	PyObject *py_ret = PyObject_CallObject(cb->func, args);
	py_error();
	Py_XDECREF(py_ret);
	Py_XDECREF(args);
	Py_XDECREF(py_pressed);

	unlock_callback();
}

static void defer_hotkey_pressed(void *p_cb)
{
	hotkey_pressed(p_cb, true);
}

static void defer_hotkey_unpressed(void *p_cb)
{
	hotkey_pressed(p_cb, false);
}

static inline PyObject *py_invalid_hotkey_id()
{
	return PyLong_FromUnsignedLongLong(OBS_INVALID_HOTKEY_ID);
}

static void hotkey_callback(void *p_cb, obs_hotkey_id id, obs_hotkey_t *hotkey, bool pressed)
{
	struct python_obs_callback *cb = p_cb;

	if (script_callback_removed(&cb->base))
		return;

	if (pressed)
		defer_call_post(defer_hotkey_pressed, cb);
	else
		defer_call_post(defer_hotkey_unpressed, cb);

	UNUSED_PARAMETER(hotkey);
	UNUSED_PARAMETER(id);
}

static PyObject *hotkey_unregister(PyObject *self, PyObject *args)
{
	PyObject *py_cb = NULL;

	if (!parse_args(args, "O", &py_cb))
		return python_none();
	if (!py_cb || !PyFunction_Check(py_cb))
		return python_none();

	struct obs_python_script *script = active_python_script("obs_hotkey_unregister");
	if (!script)
		return NULL;

	struct python_obs_callback *cb = find_python_obs_callback(script, py_cb);
	if (cb)
		remove_python_obs_callback(cb);

	UNUSED_PARAMETER(self);
	return python_none();
}

static PyObject *hotkey_register_frontend(PyObject *self, PyObject *args)
{
	const char *name;
	const char *desc;
	obs_hotkey_id id;
	PyObject *py_cb;

	if (!parse_args(args, "ssO", &name, &desc, &py_cb))
		return py_invalid_hotkey_id();
	if (!py_cb || !PyFunction_Check(py_cb))
		return py_invalid_hotkey_id();

	struct obs_python_script *script = active_python_script("obs_hotkey_register_frontend");
	if (!script)
		return NULL;

	struct python_obs_callback *cb = add_python_obs_callback(script, py_cb);

	/* Only the callback is safe to use from here on, not the script. */
	cb->base.on_remove = on_remove_unfinished;
	release_python();
	id = obs_hotkey_register_frontend(name, desc, hotkey_callback, cb);
	reacquire_python();
	calldata_set_int(&cb->base.extra, "id", (long long)id);
	finish_registration(cb, on_remove_hotkey);

	if (id == OBS_INVALID_HOTKEY_ID && !script_callback_removed(&cb->base))
		remove_python_obs_callback(cb);

	UNUSED_PARAMETER(self);
	return PyLong_FromUnsignedLongLong(id);
}

/* -------------------------------------------- */

static bool button_prop_clicked(obs_properties_t *props, obs_property_t *p, void *p_cb)
{
	struct python_obs_callback *cb = p_cb;
	bool ret = false;

	if (script_callback_removed(&cb->base))
		return false;

	lock_callback(cb);
	if (script_callback_removed(&cb->base)) {
		unlock_callback();
		return false;
	}

	PyObject *py_props = NULL;
	PyObject *py_p = NULL;

	if (libobs_to_py(obs_properties_t, props, false, &py_props) && libobs_to_py(obs_property_t, p, false, &py_p)) {

		PyObject *args = Py_BuildValue("(OO)", py_props, py_p);
		PyObject *py_ret = PyObject_CallObject(cb->func, args);
		if (!py_error())
			ret = py_ret == Py_True;
		Py_XDECREF(py_ret);
		Py_XDECREF(args);
	}

	Py_XDECREF(py_p);
	Py_XDECREF(py_props);

	unlock_callback();

	return ret;
}

static PyObject *properties_add_button(PyObject *self, PyObject *args)
{
	obs_properties_t *props;
	obs_property_t *p;
	PyObject *py_props;
	PyObject *py_ret;
	const char *name;
	const char *text;
	PyObject *py_cb;

	if (!parse_args(args, "OssO", &py_props, &name, &text, &py_cb))
		return python_none();
	if (!py_to_libobs(obs_properties_t, py_props, &props))
		return python_none();
	if (!py_cb || !PyFunction_Check(py_cb))
		return python_none();

	struct obs_python_script *script = active_python_script("obs_properties_add_button");
	if (!script)
		return NULL;

	struct python_obs_callback *cb = add_python_obs_callback(script, py_cb);
	p = obs_properties_add_button2(props, name, text, button_prop_clicked, cb);

	if (!p || !libobs_to_py(obs_property_t, p, false, &py_ret))
		return python_none();

	UNUSED_PARAMETER(self);
	return py_ret;
}

/* -------------------------------------------- */

static bool modified_callback(void *p_cb, obs_properties_t *props, obs_property_t *p, obs_data_t *settings)
{
	struct python_obs_callback *cb = p_cb;
	bool ret = false;

	if (script_callback_removed(&cb->base))
		return false;

	lock_callback(cb);
	if (script_callback_removed(&cb->base)) {
		unlock_callback();
		return false;
	}

	PyObject *py_props = NULL;
	PyObject *py_p = NULL;
	PyObject *py_settings = NULL;

	if (libobs_to_py(obs_properties_t, props, false, &py_props) && libobs_to_py(obs_property_t, p, false, &py_p) &&
	    libobs_to_py(obs_data_t, settings, false, &py_settings)) {

		PyObject *args = Py_BuildValue("(OOO)", py_props, py_p, py_settings);
		PyObject *py_ret = PyObject_CallObject(cb->func, args);
		if (!py_error())
			ret = py_ret == Py_True;
		Py_XDECREF(py_ret);
		Py_XDECREF(args);
	}

	Py_XDECREF(py_settings);
	Py_XDECREF(py_p);
	Py_XDECREF(py_props);

	unlock_callback();

	return ret;
}

static PyObject *property_set_modified_callback(PyObject *self, PyObject *args)
{
	PyObject *py_p;
	PyObject *py_cb;
	obs_property_t *p;

	if (!parse_args(args, "OO", &py_p, &py_cb))
		return python_none();
	if (!py_to_libobs(obs_property_t, py_p, &p))
		return python_none();
	if (!py_cb || !PyFunction_Check(py_cb))
		return python_none();

	struct obs_python_script *script = active_python_script("obs_property_set_modified_callback");
	if (!script)
		return NULL;

	struct python_obs_callback *cb = add_python_obs_callback(script, py_cb);
	obs_property_set_modified_callback2(p, modified_callback, cb);

	UNUSED_PARAMETER(self);
	return python_none();
}

/* -------------------------------------------- */

static PyObject *remove_current_callback(PyObject *self, PyObject *args)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(args);

	struct python_call *call = cur_python_script ? NULL : find_python_call();
	struct python_obs_callback *cb = call ? call->cb : cur_python_cb;
	if (cb)
		remove_python_obs_callback(cb);
	return python_none();
}

/* -------------------------------------------- */

static PyObject *calldata_source(PyObject *self, PyObject *args)
{
	PyObject *py_ret = NULL;
	PyObject *py_cd = NULL;

	calldata_t *cd;
	const char *name;

	UNUSED_PARAMETER(self);

	if (!parse_args(args, "Os", &py_cd, &name))
		goto fail;
	if (!py_to_libobs(calldata_t, py_cd, &cd))
		goto fail;

	obs_source_t *source = calldata_ptr(cd, name);
	libobs_to_py(obs_source_t, source, false, &py_ret);

fail:
	return py_ret;
}

static PyObject *calldata_sceneitem(PyObject *self, PyObject *args)
{
	PyObject *py_ret = NULL;
	PyObject *py_cd = NULL;

	calldata_t *cd;
	const char *name;

	UNUSED_PARAMETER(self);

	if (!parse_args(args, "Os", &py_cd, &name))
		goto fail;
	if (!py_to_libobs(calldata_t, py_cd, &cd))
		goto fail;

	obs_sceneitem_t *item = calldata_ptr(cd, name);
	libobs_to_py(obs_sceneitem_t, item, false, &py_ret);

fail:
	return py_ret;
}

/* -------------------------------------------- */

/* The enumerations hold a libobs lock while they call back, so they only collect
 * the objects, with a reference to each, and need no GIL (#7946). */
struct object_list {
	DARRAY(void *) objects;
};

static PyObject *take_list(const char *type, struct object_list *list, void (*release)(void *object))
{
	PyObject *py_list = py_take_list_(type, list->objects.array, list->objects.num, release);
	da_free(list->objects);
	return py_list;
}

static bool enum_sources_proc(void *param, obs_source_t *source)
{
	struct object_list *list = param;
	void *ref = obs_source_get_ref(source);

	/* NULL: its last reference is gone, it only waits for the lock */
	if (ref)
		da_push_back(list->objects, &ref);
	return true;
}

static PyObject *enum_sources(PyObject *self, PyObject *args)
{
	UNUSED_PARAMETER(self);
	UNUSED_PARAMETER(args);

	struct object_list list = {0};

	release_python();
	obs_enum_sources(enum_sources_proc, &list);
	reacquire_python();
	return take_list("obs_source_t *", &list, py_release_source);
}

static void source_enum_filters_proc(obs_source_t *parent, obs_source_t *filter, void *param)
{
	UNUSED_PARAMETER(parent);
	enum_sources_proc(param, filter);
}

static PyObject *source_enum_filters(PyObject *self, PyObject *args)
{
	PyObject *py_source;
	obs_source_t *source;

	UNUSED_PARAMETER(self);

	if (!parse_args(args, "O", &py_source))
		return python_none();
	if (!py_to_libobs(obs_source_t, py_source, &source))
		return python_none();

	struct object_list list = {0};

	release_python();
	obs_source_enum_filters(source, source_enum_filters_proc, &list);
	reacquire_python();
	return take_list("obs_source_t *", &list, py_release_source);
}

/* -------------------------------------------- */

static bool enum_items_proc(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	struct object_list *list = param;
	void *ref = item;

	UNUSED_PARAMETER(scene);

	obs_sceneitem_addref(item);
	da_push_back(list->objects, &ref);
	return true;
}

static PyObject *scene_enum_items(PyObject *self, PyObject *args)
{
	PyObject *py_scene;
	obs_scene_t *scene;

	UNUSED_PARAMETER(self);

	if (!parse_args(args, "O", &py_scene))
		return python_none();
	if (!py_to_libobs(obs_scene_t, py_scene, &scene))
		return python_none();

	struct object_list list = {0};

	release_python();
	obs_scene_enum_items(scene, enum_items_proc, &list);
	reacquire_python();
	return take_list("obs_sceneitem_t *", &list, release_sceneitem);
}

static PyObject *sceneitem_group_enum_items(PyObject *self, PyObject *args)
{
	PyObject *py_sceneitem;
	obs_sceneitem_t *sceneitem;

	UNUSED_PARAMETER(self);

	if (!parse_args(args, "O", &py_sceneitem))
		return python_none();
	if (!py_to_libobs(obs_sceneitem_t, py_sceneitem, &sceneitem))
		return python_none();

	struct object_list list = {0};

	release_python();
	obs_sceneitem_group_enum_items(sceneitem, enum_items_proc, &list);
	reacquire_python();
	return take_list("obs_sceneitem_t *", &list, release_sceneitem);
}

/* -------------------------------------------- */

static void release_objects(struct object_list *list, void (*release)(void *object))
{
	release_python();
	for (size_t i = 0; i < list->objects.num; i++)
		release(list->objects.array[i]);
	reacquire_python();
	da_free(list->objects);
}

static PyObject *source_list_release(PyObject *self, PyObject *args)
{
	PyObject *list;
	struct object_list objects = {0};
	if (!parse_args(args, "O", &list))
		return python_none();

	Py_ssize_t count = PyList_Size(list);
	for (Py_ssize_t i = 0; i < count; i++) {
		PyObject *py_source = PyList_GetItem(list, i);
		void *source;

		if (py_to_libobs(obs_source_t, py_source, &source))
			da_push_back(objects.objects, &source);
	}
	release_objects(&objects, py_release_source);

	UNUSED_PARAMETER(self);
	return python_none();
}

static PyObject *sceneitem_list_release(PyObject *self, PyObject *args)
{
	PyObject *list;
	struct object_list objects = {0};
	if (!parse_args(args, "O", &list))
		return python_none();

	Py_ssize_t count = PyList_Size(list);
	for (Py_ssize_t i = 0; i < count; i++) {
		PyObject *py_item = PyList_GetItem(list, i);
		void *item;

		if (py_to_libobs(obs_sceneitem_t, py_item, &item))
			da_push_back(objects.objects, &item);
	}
	release_objects(&objects, release_sceneitem);

	UNUSED_PARAMETER(self);
	return python_none();
}

/* -------------------------------------------- */

struct dstr cur_py_log_chunk = {0};

static PyObject *py_script_log_internal(PyObject *self, PyObject *args, bool add_endl)
{
	static bool calling_self = false;
	int log_level;
	const char *msg;

	UNUSED_PARAMETER(self);

	if (calling_self)
		return python_none();
	calling_self = true;

	/* ------------------- */

	if (!parse_args(args, "is", &log_level, &msg))
		goto fail;
	if (!msg || !*msg)
		goto fail;

	dstr_cat(&cur_py_log_chunk, msg);
	if (add_endl)
		dstr_cat(&cur_py_log_chunk, "\n");

	struct python_call *call = cur_python_script ? NULL : find_python_call();
	struct obs_python_script *script = call ? call->script : cur_python_script;
	const char *start = cur_py_log_chunk.array;
	char *endl = strchr(start, '\n');

	while (endl) {
		*endl = 0;
		if (script)
			script_log(&script->base, log_level, "%s", start);
		else
			script_log(NULL, log_level, "%s", start);
		*endl = '\n';

		start = endl + 1;
		endl = strchr(start, '\n');
	}

	if (start) {
		size_t len = strlen(start);
		if (len)
			memmove(cur_py_log_chunk.array, start, len);
		dstr_resize(&cur_py_log_chunk, len);
	}

	/* ------------------- */

fail:
	calling_self = false;
	return python_none();
}

static PyObject *py_script_log_no_endl(PyObject *self, PyObject *args)
{
	return py_script_log_internal(self, args, false);
}

static PyObject *py_script_log(PyObject *self, PyObject *args)
{
	return py_script_log_internal(self, args, true);
}

/* -------------------------------------------- */

/* Makes the script of find_python_call() the current one for the tick callback
 * functions. Workaround: they should call active_python_script() themselves,
 * but test_python_tick_callback_deferred_add.c compiles them without it. Remove
 * this when that test goes (#7946). Their "O" argument runs no Python code. */
static PyObject *call_with_script(PyCFunction func, PyObject *self, PyObject *args)
{
	struct python_call *caller = cur_python_script ? NULL : find_python_call();
	if (!caller)
		return func(self, args);

	struct python_call call;
	enter_python_call(&call, caller->script, caller->cb);
	PyObject *py_ret = func(self, args);
	leave_python_call(&call);
	return py_ret;
}

static PyObject *remove_tick_callback(PyObject *self, PyObject *args)
{
	return call_with_script(obs_python_remove_tick_callback, self, args);
}

static PyObject *add_tick_callback(PyObject *self, PyObject *args)
{
	return call_with_script(obs_python_add_tick_callback, self, args);
}

static void add_hook_functions(PyObject *module)
{
	static PyMethodDef funcs[] = {
#define DEF_FUNC(n, c) {n, c, METH_VARARGS, NULL}

		DEF_FUNC("script_log_no_endl", py_script_log_no_endl),
		DEF_FUNC("script_log", py_script_log),
		DEF_FUNC("timer_remove", timer_remove),
		DEF_FUNC("timer_add", timer_add),
		DEF_FUNC("calldata_source", calldata_source),
		DEF_FUNC("calldata_sceneitem", calldata_sceneitem),
		DEF_FUNC("source_list_release", source_list_release),
		DEF_FUNC("sceneitem_list_release", sceneitem_list_release),
		DEF_FUNC("obs_enum_sources", enum_sources),
		DEF_FUNC("obs_source_enum_filters", source_enum_filters),
		DEF_FUNC("obs_scene_enum_items", scene_enum_items),
		DEF_FUNC("obs_sceneitem_group_enum_items", sceneitem_group_enum_items),
		DEF_FUNC("obs_remove_tick_callback", remove_tick_callback),
		DEF_FUNC("obs_add_tick_callback", add_tick_callback),
		DEF_FUNC("signal_handler_disconnect", obs_python_signal_handler_disconnect),
		DEF_FUNC("signal_handler_connect", obs_python_signal_handler_connect),
		DEF_FUNC("signal_handler_disconnect_global", obs_python_signal_handler_disconnect_global),
		DEF_FUNC("signal_handler_connect_global", obs_python_signal_handler_connect_global),
		DEF_FUNC("obs_hotkey_unregister", hotkey_unregister),
		DEF_FUNC("obs_hotkey_register_frontend", hotkey_register_frontend),
		DEF_FUNC("obs_properties_add_button", properties_add_button),
		DEF_FUNC("obs_property_set_modified_callback", property_set_modified_callback),
		DEF_FUNC("remove_current_callback", remove_current_callback),

#undef DEF_FUNC
		{0}};

	add_functions_to_py_module(module, funcs);
}

/* -------------------------------------------- */

void obs_python_script_update(obs_script_t *script, obs_data_t *settings);

bool obs_python_script_load(obs_script_t *s)
{
	struct obs_python_script *data = (struct obs_python_script *)s;
	if (python_loaded && !data->base.loaded) {
		lock_python();
		if (!data->module)
			add_to_python_path(data->dir.array);
		data->base.loaded = load_python_script(data);
		unlock_python();

		if (data->base.loaded) {
			blog(LOG_INFO, "[obs-scripting]: Loaded python script: %s", data->base.file.array);
			obs_python_script_update(s, NULL);
		}
	}

	return data->base.loaded;
}

obs_script_t *obs_python_script_create(const char *path, obs_data_t *settings)
{
	struct obs_python_script *data = bzalloc(sizeof(*data));

	data->base.type = OBS_SCRIPT_LANG_PYTHON;

	dstr_copy(&data->base.path, path);
	dstr_replace(&data->base.path, "\\", "/");
	path = data->base.path.array;

	const char *slash = path && *path ? strrchr(path, '/') : NULL;
	if (slash) {
		slash++;
		dstr_copy(&data->base.file, slash);
		dstr_left(&data->dir, &data->base.path, (size_t)(slash - path));
	} else {
		dstr_copy(&data->base.file, path);
	}

	path = data->base.file.array;
	dstr_copy_dstr(&data->name, &data->base.file);

	const char *ext = strstr(path, ".py");
	if (ext)
		dstr_resize(&data->name, (size_t)(ext - path));

	data->base.settings = obs_data_create();
	if (settings)
		obs_data_apply(data->base.settings, settings);

	if (!python_loaded)
		return (obs_script_t *)data;

	lock_python();
	add_to_python_path(data->dir.array);
	data->base.loaded = load_python_script(data);
	if (data->base.loaded) {
		blog(LOG_INFO, "[obs-scripting]: Loaded python script: %s", data->base.file.array);
		obs_python_script_update(&data->base, NULL);
	}
	unlock_python();

	return (obs_script_t *)data;
}

void obs_python_script_unload(obs_script_t *s)
{
	struct obs_python_script *data = (struct obs_python_script *)s;

	if (!s->loaded || !python_loaded)
		return;

	/* ---------------------------- */
	/* mark callbacks as removed    */

	lock_python();

	/* XXX: scripts can potentially make callbacks when this happens, so
	 * this probably still isn't ideal as we can't predict how the
	 * processor or operating system is going to schedule things. a more
	 * ideal method would be to reference count the script objects and
	 * atomically share ownership with callbacks when they're called. */
	struct script_callback *cb = data->first_callback;
	while (cb) {
		os_atomic_set_bool(&cb->removed, true);
		cb = cb->next;
	}

	unlock_python();

	/* ---------------------------- */
	/* unhook tick function         */

	if (data->p_prev_next_tick) {
		pthread_mutex_lock(&tick_mutex);

		struct obs_python_script *next = data->next_tick;
		if (next)
			next->p_prev_next_tick = data->p_prev_next_tick;
		*data->p_prev_next_tick = next;
		os_atomic_dec_long(&tick_scripts);

		pthread_mutex_unlock(&tick_mutex);

		data->p_prev_next_tick = NULL;
		data->next_tick = NULL;
	}

	relock_python();

	Py_XDECREF(data->tick);
	Py_XDECREF(data->script_tick);
	Py_XDECREF(data->save);
	Py_XDECREF(data->update);
	Py_XDECREF(data->get_properties);
	data->tick = NULL;
	data->script_tick = NULL;
	data->save = NULL;
	data->update = NULL;
	data->get_properties = NULL;

	/* ---------------------------- */
	/* remove all callbacks         */

	cb = data->first_callback;
	while (cb) {
		struct script_callback *next = cb->next;
		remove_script_callback(cb);
		cb = next;
	}

	/* ---------------------------- */
	/* unload                       */

	unload_python_script(data);

	forget_python_script(data);
	unlock_python();

	s->loaded = false;

	blog(LOG_INFO, "[obs-scripting]: Unloaded python script: %s", data->base.file.array);
}

void obs_python_script_destroy(obs_script_t *s)
{
	struct obs_python_script *data = (struct obs_python_script *)s;

	if (data) {
		if (python_loaded) {
			lock_python();
			/* A script that failed to load was not unloaded. */
			forget_python_script(data);
			Py_XDECREF(data->module);
			unlock_python();
		}

		dstr_free(&data->base.path);
		dstr_free(&data->base.file);
		dstr_free(&data->base.desc);
		obs_data_release(data->base.settings);
		dstr_free(&data->dir);
		dstr_free(&data->name);
		bfree(data);
	}
}

void obs_python_script_update(obs_script_t *s, obs_data_t *settings)
{
	struct obs_python_script *data = (struct obs_python_script *)s;

	if (!s->loaded || !python_loaded)
		return;
	if (!data->update)
		return;

	if (settings)
		obs_data_apply(s->settings, settings);

	lock_python();
	struct python_call call;
	enter_python_call(&call, data, cur_python_cb);

	PyObject *py_settings;
	if (libobs_to_py(obs_data_t, s->settings, false, &py_settings)) {
		PyObject *args = Py_BuildValue("(O)", py_settings);
		PyObject *ret = PyObject_CallObject(data->update, args);
		py_error();

		Py_XDECREF(ret);
		Py_XDECREF(args);
		Py_XDECREF(py_settings);
	}

	leave_python_call(&call);
	unlock_python();
}

obs_properties_t *obs_python_script_get_properties(obs_script_t *s)
{
	struct obs_python_script *data = (struct obs_python_script *)s;
	obs_properties_t *props = NULL;

	if (!s->loaded || !python_loaded)
		return NULL;
	if (!data->get_properties)
		return NULL;

	lock_python();
	struct python_call call;
	enter_python_call(&call, data, cur_python_cb);

	PyObject *ret = PyObject_CallObject(data->get_properties, NULL);
	if (!py_error())
		py_to_libobs(obs_properties_t, ret, &props);
	Py_XDECREF(ret);

	leave_python_call(&call);
	unlock_python();

	return props;
}

void obs_python_script_save(obs_script_t *s)
{
	struct obs_python_script *data = (struct obs_python_script *)s;

	if (!s->loaded || !python_loaded)
		return;
	if (!data->save)
		return;

	lock_python();
	struct python_call call;
	enter_python_call(&call, data, cur_python_cb);

	PyObject *py_settings;
	if (libobs_to_py(obs_data_t, s->settings, false, &py_settings)) {
		PyObject *args = Py_BuildValue("(O)", py_settings);
		PyObject *ret = PyObject_CallObject(data->save, args);
		py_error();
		Py_XDECREF(ret);
		Py_XDECREF(args);
		Py_XDECREF(py_settings);
	}

	leave_python_call(&call);
	unlock_python();
}

/* -------------------------------------------- */

static void python_tick(void *param, float seconds)
{
	/* #7458: nothing registered to tick, so skip the mutexes entirely. */
	UNUSED_PARAMETER(param);
	if (os_atomic_load_long(&tick_scripts) == 0 && os_atomic_load_long(&timers) == 0)
		return;

	struct obs_python_script *data;
	uint64_t ts = obs_get_video_frame_time();

	/* --------------------------------- */
	/* process script_tick calls         */

	/* #7946: tick_mutex before the GIL, here and where scripts load and
	 * unload. A script can hand the GIL to another thread while this holds
	 * tick_mutex, so a thread that waited for tick_mutex with the GIL would
	 * never give it back. The atomic tick_scripts count guards both, so they
	 * are only taken when tick scripts exist (#7458). */
	if (os_atomic_load_long(&tick_scripts) != 0) {
		pthread_mutex_lock(&tick_mutex);
		lock_python();
		data = first_tick_script;

		if (data) {
#if PY_VERSION_HEX >= 0x03090000 && !RUNTIME_LINK
			/* PyObject_CallOneArg (3.9+) takes the argument object directly and
			 * skips the tuple entirely; only the float is allocated per frame. */
			PyObject *arg = PyFloat_FromDouble((double)seconds);
#else
			/* Keep the original call ABI for Python 3.8 and runtime-linked builds. */
			PyObject *arg = Py_BuildValue("(f)", (double)seconds);
#endif
			if (!arg)
				py_error();

			struct obs_python_script *last_script = cur_python_script;

			while (data && arg) {
				cur_python_script = data;

#if PY_VERSION_HEX >= 0x03090000 && !RUNTIME_LINK
				PyObject *py_ret = PyObject_CallOneArg(data->tick, arg);
#else
				PyObject *py_ret = PyObject_CallObject(data->tick, arg);
#endif
				Py_XDECREF(py_ret);
				py_error();

				data = data->next_tick;
			}

			cur_python_script = last_script;

			Py_XDECREF(arg);
		}

		unlock_python();
		pthread_mutex_unlock(&tick_mutex);
	}

	/* --------------------------------- */
	/* process timers                    */

	pthread_mutex_lock(&timer_mutex);
	struct python_obs_timer *timer = first_timer;
	while (timer) {
		struct python_obs_timer *next = timer->next;
		struct python_obs_callback *cb = python_obs_timer_cb(timer);

		if (script_callback_removed(&cb->base)) {
			python_obs_timer_remove(timer);
		} else {
			uint64_t elapsed = ts - timer->last_ts;

			if (elapsed >= timer->interval) {
				/* timer_call takes the GIL itself via lock_callback. */
				timer_call(&cb->base);

				timer->last_ts += timer->interval;
			}
		}

		timer = next;
	}
	pthread_mutex_unlock(&timer_mutex);
}

/* -------------------------------------------- */

void obs_python_unload(void);

bool obs_scripting_python_runtime_linked(void)
{
	return (bool)RUNTIME_LINK;
}

void obs_scripting_python_version(char *version, size_t version_length)
{
#if RUNTIME_LINK
	snprintf(version, version_length, "%d.%d", python_version.major, python_version.minor);
#else
	snprintf(version, version_length, "%d.%d", PY_MAJOR_VERSION, PY_MINOR_VERSION);
#endif
}

bool obs_scripting_python_loaded(void)
{
	return python_loaded;
}

void obs_python_load(void)
{
	da_init(python_paths);

	pthread_mutex_init(&tick_mutex, NULL);
	pthread_mutex_init_recursive(&timer_mutex);

	mutexes_loaded = true;
}

#ifdef ENABLE_FRONTEND
extern void add_python_frontend_funcs(PyObject *module);
#endif

static bool python_loaded_at_all = false;

bool obs_scripting_load_python(const char *python_path)
{
	if (python_loaded)
		return true;

	/* Use external python on windows and mac */
#if RUNTIME_LINK
	if (!import_python(python_path, &python_version))
		return false;

	if (python_path && *python_path) {
		struct dstr home = {0};
		obs_python_host_home(&home, python_path, python_version.major, python_version.minor);
		os_utf8_to_wcs(home.array, 0, home_path, sizeof(home_path) / sizeof(home_path[0]));
		dstr_free(&home);
		Py_SetPythonHome(home_path);
	}
#else
	UNUSED_PARAMETER(python_path);
#endif

	Py_Initialize();
	if (!Py_IsInitialized())
		return false;

#if RUNTIME_LINK
	if (python_version.major == 3 && python_version.minor < 7) {
		PyEval_InitThreads();
		if (!PyEval_ThreadsInitialized())
			return false;
	}
#elif PY_VERSION_HEX < 0x03070000
	PyEval_InitThreads();
	if (!PyEval_ThreadsInitialized())
		return false;
#endif

	/* ---------------------------------------------- */
	/* Must set arguments for guis to work            */

	wchar_t *argv[] = {L"", NULL};
	int argc = sizeof(argv) / sizeof(wchar_t *) - 1;

	PRAGMA_WARN_PUSH
	PRAGMA_WARN_DEPRECATION
	PySys_SetArgv(argc, argv);
	PRAGMA_WARN_POP

	if (obs_python_host_no_bytecode()) {
		PyRun_SimpleString("import sys");
		PyRun_SimpleString("sys.dont_write_bytecode = True");
	}

#ifdef DEBUG_PYTHON_STARTUP
	/* ---------------------------------------------- */
	/* Debug logging to file if startup is failing    */

	PyRun_SimpleString("import os");
	PyRun_SimpleString("import sys");
	PyRun_SimpleString("os.environ['PYTHONUNBUFFERED'] = '1'");
	PyRun_SimpleString("sys.stdout = open('./stdOut.txt','w',1)");
	PyRun_SimpleString("sys.stderr = open('./stdErr.txt','w',1)");
	PyRun_SimpleString("print(sys.version)");
#endif

	/* ---------------------------------------------- */
	/* Load main interface module                     */

	obs_python_host_module_dirs(add_to_python_path);

	py_obspython = PyImport_ImportModule("obspython");
	bool success = !py_error();
	if (!success) {
		warn("Error importing obspython.py', unloading obs-python");
		goto out;
	}

	python_loaded = PyRun_SimpleString(python_startup_script) == 0;
	py_error();

	add_hook_functions(py_obspython);
	py_error();

#ifdef ENABLE_FRONTEND
	add_python_frontend_funcs(py_obspython);
	py_error();
#endif

out:
	/* ---------------------------------------------- */
	/* Free data                                      */

	PyEval_ReleaseThread(PyGILState_GetThisThreadState());

	if (!success) {
		warn("Failed to load python plugin");
		obs_python_unload();
	}

	python_loaded_at_all = success;

	if (python_loaded)
		obs_add_tick_callback(python_tick, NULL);

	return python_loaded;
}

static void remove_from_libobs(struct script_callback *cb)
{
	obs_remove_tick_callback(obs_python_tick_callback, cb);

	/* The deferred-call thread has stopped, so a disconnect that it did not
	 * run is done here. */
	if (cb->on_remove == on_remove_signal) {
		struct script_signal_link *link = python_signal_link((struct python_obs_callback *)cb);
		if (script_signal_holds_ref(link))
			defer_disconnect(cb);
		else if (link->connected)
			keep_detached_script_callback(cb);
	} else if (cb->on_remove == on_remove_signal_global)
		defer_disconnect_global(cb);
	else if (cb->on_remove == on_remove_signal_unowned || cb->on_remove == on_remove_unfinished)
		keep_detached_script_callback(cb);
}

/* #7947: obs_scripting_unload() calls this before it frees the detached
 * callbacks. */
void obs_python_remove_detached_callbacks(void);
void obs_python_remove_detached_callbacks(void)
{
	remove_detached_script_callbacks(remove_from_libobs);
}

void obs_python_unload(void)
{
	/* Out of libobs first: python_tick uses the mutexes and the interpreter. */
	if (python_loaded_at_all)
		obs_remove_tick_callback(python_tick, NULL);

	if (mutexes_loaded) {
		pthread_mutex_destroy(&tick_mutex);
		pthread_mutex_destroy(&timer_mutex);
	}

	if (!python_loaded_at_all)
		return;

	if (python_loaded && Py_IsInitialized()) {
		PyGILState_Ensure();

		Py_XDECREF(py_obspython);
		Py_Finalize();
	}

	/* The interpreter is finalized and its SWIG type table is gone: drop the
	 * cached swig_type_info pointers so a reload re-queries (#7458). */
	python_swig_cache_num = 0;

	/* ---------------------- */

	for (size_t i = 0; i < python_paths.num; i++)
		bfree(python_paths.array[i]);
	da_free(python_paths);

	dstr_free(&cur_py_log_chunk);

	python_loaded_at_all = false;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef PY_SWIG_TYPE_CACHE_SIZE
#undef libobs_to_py
#undef py_to_libobs
#undef lock_callback
#undef unlock_callback
