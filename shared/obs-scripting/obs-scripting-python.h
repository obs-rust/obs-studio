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

#pragma once

/* ---------------------------- */

#define SWIG_TYPE_TABLE obspython
/* MSVC warnings in Python.h and the SWIG runtime are off for the Python
 * groups (cmake/python.cmake). */
#include "obs-scripting-python-import.h"

#include <structmember.h>
#include "swig/swigpyrun.h"

/* ---------------------------- */

#include "obs-scripting-internal.h"
#include "obs-scripting-callback.h"

#include <callback/calldata.h>
#include <util/threading.h>
#include <util/base.h>

#define do_log(level, format, ...) blog(level, "[Python] " format, ##__VA_ARGS__)

#define warn(format, ...) do_log(LOG_WARNING, format, ##__VA_ARGS__)
#define info(format, ...) do_log(LOG_INFO, format, ##__VA_ARGS__)
#define debug(format, ...) do_log(LOG_DEBUG, format, ##__VA_ARGS__)

/* ------------------------------------------------------------ */

struct python_obs_callback;

struct obs_python_script {
	obs_script_t base;

	struct dstr dir;
	struct dstr name;

	PyObject *module;

	PyObject *save;
	PyObject *update;
	PyObject *get_properties;

	struct script_callback *first_callback;

	PyObject *tick; /* call_script_tick() for script_tick */
	PyObject *script_tick;
	struct obs_python_script *next_tick;
	struct obs_python_script **p_prev_next_tick;
};

/* ------------------------------------------------------------ */

struct python_obs_callback {
	struct script_callback base;

	PyObject *func;
};

static inline struct python_obs_callback *add_python_obs_callback_extra(struct obs_python_script *script,
									PyObject *func, size_t extra_size)
{
	struct python_obs_callback *cb =
		add_script_callback(&script->first_callback, (obs_script_t *)script, sizeof(*cb) + extra_size);

	Py_XINCREF(func);
	cb->func = func;
	return cb;
}

static inline struct python_obs_callback *add_python_obs_callback(struct obs_python_script *script, PyObject *func)
{
	return add_python_obs_callback_extra(script, func, 0);
}

static inline void *python_obs_callback_extra_data(struct python_obs_callback *cb)
{
	return (void *)&cb[1];
}

static inline struct obs_python_script *python_obs_callback_script(struct python_obs_callback *cb)
{
	return (struct obs_python_script *)cb->base.script;
}

static inline struct python_obs_callback *find_next_python_obs_callback(struct obs_python_script *script,
									struct python_obs_callback *cb, PyObject *func)
{
	cb = cb ? (struct python_obs_callback *)cb->base.next : (struct python_obs_callback *)script->first_callback;

	while (cb) {
		if (cb->func == func)
			break;
		cb = (struct python_obs_callback *)cb->base.next;
	}

	return cb;
}

static inline struct python_obs_callback *find_python_obs_callback(struct obs_python_script *script, PyObject *func)
{
	return find_next_python_obs_callback(script, NULL, func);
}

static inline void remove_python_obs_callback(struct python_obs_callback *cb)
{
	remove_script_callback(&cb->base);

	Py_XDECREF(cb->func);
	cb->func = NULL;
}

static inline void just_free_python_obs_callback(struct python_obs_callback *cb)
{
	just_free_script_callback(&cb->base);
}

static inline void free_python_obs_callback(struct python_obs_callback *cb)
{
	free_script_callback(&cb->base);
}

/* ------------------------------------------------------------ */

static int parse_args_(PyObject *args, const char *func, const char *format, ...)
{
	char new_format[128];
	va_list va_args;
	int ret;

	snprintf(new_format, sizeof(new_format), "%s:%s", format, func);

	va_start(va_args, format);
	ret = PyArg_VaParse(args, new_format, va_args);
	va_end(va_args);

	return ret;
}

#define parse_args(args, format, ...) parse_args_(args, __FUNCTION__, format, ##__VA_ARGS__)

static inline bool py_error_(const char *func, int line)
{
	if (PyErr_Occurred()) {
		warn("Python failure in %s:%d:", func, line);
		PyErr_Print();
		return true;
	}
	return false;
}

#define py_error() py_error_(__FUNCTION__, __LINE__)

#define lock_python() PyGILState_STATE gstate = PyGILState_Ensure()
#define relock_python() gstate = PyGILState_Ensure()
#define unlock_python() PyGILState_Release(gstate)

/* Around a libobs or frontend call that can wait for a lock or for another
 * thread, or that can run callbacks: whoever it waits for may need the GIL
 * (#7946). Python objects must not be used in between, and afterwards the
 * script may be unloaded. */
#define release_python() PyThreadState *thread_state = PyEval_SaveThread()
#define reacquire_python() PyEval_RestoreThread(thread_state)

struct py_source;
typedef struct py_source py_source_t;

extern PyObject *py_libobs;
/* The script and the callback that this thread runs. Python hands the GIL to
 * other threads in the middle of a call, so each thread has its own, as in Lua
 * (#7948). NULL on a thread that the script started. */
extern THREAD_LOCAL struct python_obs_callback *cur_python_cb;
extern THREAD_LOCAL struct obs_python_script *cur_python_script;

/* One call that OBS makes to a script. Only touched with the GIL held. */
struct python_call {
	struct obs_python_script *script;
	struct python_obs_callback *cb;
	struct obs_python_script *last_script;
	struct python_obs_callback *last_cb;
	/* cur_python_script and cur_python_cb of the thread that runs the call */
	struct obs_python_script **cur_script;
	struct python_obs_callback **cur_cb;
	struct python_call *next;
	struct python_call **p_prev_next;
};

extern void enter_python_call(struct python_call *call, struct obs_python_script *script,
			      struct python_obs_callback *cb);
extern void leave_python_call(struct python_call *call);

/* The script that the calling Python code belongs to, or NULL with a
 * RuntimeError. Valid while the GIL is held, so ask after the arguments are
 * converted: that can run Python code. */
extern struct obs_python_script *active_python_script(const char *function);

extern void py_to_obs_source_info(py_source_t *py_info);
extern PyObject *py_obs_register_source(PyObject *self, PyObject *args);
extern PyObject *py_obs_get_script_config_path(PyObject *self, PyObject *args);
extern void add_functions_to_py_module(PyObject *module, PyMethodDef *method_list);

/* ------------------------------------------------------------ */
/* Warning: the following functions expect python to be locked! */

extern bool py_to_libobs_(const char *type, PyObject *py_in, void *libobs_out, const char *id, const char *func,
			  int line);

extern bool libobs_to_py_(const char *type, void *libobs_in, bool ownership, PyObject **py_out, const char *id,
			  const char *func, int line);

/* A list of the objects, which takes over the caller's reference to each. NULL
 * with a Python exception, and without the references, when that fails. */
extern PyObject *py_take_list_(const char *type, void *const *objects, size_t num, void (*release)(void *object));
extern void py_release_source(void *source);

extern bool py_call(PyObject *call, PyObject **ret, const char *arg_def, ...);
extern bool py_import_script(const char *name);

static inline PyObject *python_none(void)
{
	PyObject *none = Py_None;
	Py_INCREF(none);
	return none;
}
