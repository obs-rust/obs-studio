/* #7458: the SWIG typed helpers must resolve each type descriptor once per
 * interpreter instead of running SWIG_TypeQuery on every wrap/unwrap, the Lua
 * enumeration callbacks must fill their table with a counter instead of
 * lua_rawlen, and the Python cache must reset when the interpreter
 * finalizes. The production helpers, enum callbacks and obs_python_unload are
 * extracted at configure time and compiled here against counting SWIG doubles;
 * no LuaJIT or Python link is required. The characterization is the
 * SWIG_TypeQuery call count, per-interpreter cache isolation, and the
 * python_unload cache reset. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#include <pthread.h>

/* ---- minimal stand-ins for the scripting types ---- */

typedef struct lua_state_stub {
	int id;
} lua_State;

/* Complete stand-ins: the harness instantiates a few of these, so an opaque
 * forward declaration is not enough. The extracted fragments only ever use
 * pointers, so the contents do not matter. */
typedef struct _object {
	int opaque;
} PyObject;

#ifndef UNUSED_PARAMETER
#define UNUSED_PARAMETER(x) ((void)(x))
#endif

/* A function, not ((void)0): the extracted helpers read id, func and line
 * only in their warn() calls, so a stand-in that drops its arguments leaves
 * those parameters unreferenced (MSVC C4100 under /WX, #7523). */
static void swig_cache_warn(const char *format, ...)
{
	UNUSED_PARAMETER(format);
}
#define warn(...) swig_cache_warn(__VA_ARGS__)

typedef struct swig_type_info {
	int opaque;
} swig_type_info;

/* Mirror of the production cache shape (obs-scripting-lua.h). The extracted
 * query functions compile against these stand-ins; a production rename breaks
 * the build here, which is the point. */
#define SWIG_TYPE_CACHE_SIZE 64

struct swig_type_cache_entry {
	const char *type;
	swig_type_info *info;
};

/* Mirrors of the production callback shapes (obs-scripting-callback.h,
 * obs-scripting-lua.h) so the extracted unload section compiles. */
struct script_callback {
	struct script_callback *next;
	volatile bool removed;
};

struct lua_obs_callback {
	struct script_callback base;
};

struct obs_lua_script {
	lua_State *script;
	struct swig_type_cache_entry swig_cache[SWIG_TYPE_CACHE_SIZE];
	size_t swig_cache_num;
	pthread_mutex_t mutex;
	struct script_callback *first_callback;
};

/* Mirror of the production enum parameter (obs-scripting-lua.c.h). Unused in
 * the RED state, where the extracted callbacks take the lua_State directly. */
struct lua_enum_param {
	lua_State *script;
	int idx;
};

typedef struct obs_source {
	int opaque;
} obs_source_t;
typedef struct obs_scene {
	int opaque;
} obs_scene_t;
typedef struct obs_sceneitem {
	int opaque;
} obs_sceneitem_t;

/* ---- shared SWIG stand-in ---- */

static swig_type_info swig_fake_type;

/* ---- Lua phase doubles ---- */

static unsigned int lua_query_count;

static swig_type_info *lua_swig_type_query(lua_State *script, const char *type)
{
	(void)script;
	(void)type;
	lua_query_count++;
	return &swig_fake_type;
}

static int lua_swig_convert_ptr(lua_State *script, int lua_idx, void *libobs_out, swig_type_info *info, int flags)
{
	(void)script;
	(void)lua_idx;
	(void)info;
	(void)flags;
	/* The caller passes the address of its output pointer as void *. */
	*(void **)libobs_out = &swig_fake_type;
	return 0; /* SWIG_OK */
}

static void lua_swig_new_pointer_obj(lua_State *script, void *libobs_in, swig_type_info *info, int flags)
{
	(void)script;
	(void)libobs_in;
	(void)info;
	(void)flags;
}

static bool lua_swig_is_ok(int ret)
{
	return ret == 0;
}

/* ---- Lua enum doubles ---- */

static unsigned int lua_rawlen_count;
static unsigned int lua_rawseti_count;
static int lua_rawseti_last_index;
static unsigned int lua_newtable_count;

static void lua_newtable(lua_State *script)
{
	(void)script;
	lua_newtable_count++;
}

/* Macro, not a function: in the GREEN state the extracted callbacks no longer
 * call it, and an unused static function would warn. */
#define lua_rawlen(script, idx) ((void)(script), (void)(idx), lua_rawlen_count++, (size_t)0)

static void lua_rawseti(lua_State *script, int idx, int value)
{
	(void)script;
	(void)idx;
	lua_rawseti_count++;
	lua_rawseti_last_index = value;
}

/* ---- Lua unload/load-fail doubles ---- */

static unsigned int lua_close_count;

static void lua_getglobal(lua_State *script, const char *name)
{
	(void)script;
	(void)name;
}

static int lua_pcall(lua_State *script, int nargs, int nresults, int errfn)
{
	(void)script;
	(void)nargs;
	(void)nresults;
	(void)errfn;
	return 0;
}

static void lua_settop(lua_State *script, int idx)
{
	(void)script;
	(void)idx;
}

static void lua_close(lua_State *script)
{
	(void)script;
	lua_close_count++;
}

static unsigned int remove_callback_count;

static void remove_lua_obs_callback(struct lua_obs_callback *cb)
{
	(void)cb;
	remove_callback_count++;
}

static unsigned int source_ref_count;

static obs_source_t *obs_source_get_ref(obs_source_t *source)
{
	(void)source;
	source_ref_count++;
	return source;
}

static void obs_sceneitem_addref(obs_sceneitem_t *item)
{
	(void)item;
}

static unsigned int enum_item_count;
static obs_source_t enum_source;
static obs_scene_t enum_scene;
static obs_sceneitem_t enum_item;

static void obs_enum_sources(bool (*enum_proc)(void *, obs_source_t *), void *param)
{
	for (unsigned int i = 0; i < enum_item_count; i++)
		enum_proc(param, &enum_source);
}

static void obs_source_enum_filters(obs_source_t *source, void (*callback)(obs_source_t *, obs_source_t *, void *),
				    void *param)
{
	(void)source;
	callback(&enum_source, &enum_source, param);
}

static void obs_scene_enum_items(obs_scene_t *scene, bool (*callback)(obs_scene_t *, obs_sceneitem_t *, void *),
				 void *param)
{
	(void)scene;
	for (unsigned int i = 0; i < enum_item_count; i++)
		callback(&enum_scene, &enum_item, param);
}

static void obs_sceneitem_group_enum_items(obs_sceneitem_t *group,
					   bool (*callback)(obs_scene_t *, obs_sceneitem_t *, void *), void *param)
{
	(void)group;
	for (unsigned int i = 0; i < enum_item_count; i++)
		callback(&enum_scene, &enum_item, param);
}

/* ================= Lua phase ================= */

static lua_State lua_state_a;
static lua_State lua_state_b;
static struct obs_lua_script lua_script_a;
static struct obs_lua_script lua_script_b;
static struct obs_lua_script *current_lua_script;

/* Matches the obs-scripting-lua.c.h macros so the extracted enum callbacks
 * resolve through the real extracted helpers. */
#define ls_get_libobs_obj(type, lua_index, obs_obj) \
	ls_get_libobs_obj_(script, #type " *", lua_index, obs_obj, NULL, __FUNCTION__, __LINE__)
#define ls_push_libobs_obj(type, obs_obj, ownership) \
	ls_push_libobs_obj_(script, #type " *", obs_obj, ownership, NULL, __FUNCTION__, __LINE__)

#define SWIG_TypeQuery lua_swig_type_query
#define SWIG_ConvertPtr lua_swig_convert_ptr
#define SWIG_NewPointerObj lua_swig_new_pointer_obj
#define SWIG_IsOK lua_swig_is_ok

#include "lua-swig-query-under-test.h"
#include "lua-swig-get-under-test.h"
#include "lua-swig-push-under-test.h"
#include "lua-enum-under-test.h"

#undef SWIG_TypeQuery
#undef SWIG_ConvertPtr
#undef SWIG_NewPointerObj
#undef SWIG_IsOK
#undef ls_get_libobs_obj
#undef ls_push_libobs_obj

/* The extracted production unload section (obs_lua_script_unload): the
 * script_unload callback, callback removal, and the SWIG cache clear under
 * the script mutex, up to the interpreter close. */
static void lua_unload_section(struct obs_lua_script *data)
{
	lua_State *script = data->script;
	struct lua_obs_callback *cb;

#include "lua-unload-cache-under-test.h"
}

/* The extracted production load failure path (load_lua_script): closes the
 * half-initialized state and must not leave cached descriptors reusable. */
static void lua_load_fail_section(struct obs_lua_script *data, lua_State *script, bool success)
{
#include "lua-load-fail-under-test.h"
}

/* ================= Python phase doubles ================= */

static PyObject py_none_obj;
static PyObject py_non_none_obj;

static unsigned int py_query_count;

#define Py_None ((PyObject *)&py_none_obj)
#define Py_XDECREF(ptr) ((void)(ptr))

static swig_type_info *py_swig_type_query(const char *type)
{
	(void)type;
	py_query_count++;
	return &swig_fake_type;
}

static int py_swig_convert_ptr(PyObject *py_in, void *libobs_out, swig_type_info *info, int flags)
{
	(void)py_in;
	(void)info;
	(void)flags;
	/* The caller passes the address of its output pointer as void *. */
	*(void **)libobs_out = &swig_fake_type;
	return 0; /* SWIG_OK */
}

static PyObject *py_swig_new_pointer_obj(void *libobs_in, swig_type_info *info, int flags)
{
	(void)libobs_in;
	(void)info;
	(void)flags;
	return &py_non_none_obj;
}

static bool py_swig_is_ok(int ret)
{
	return ret == 0;
}

/* Mirror of the production cache shape (obs-scripting-python.c.h). */
#define PY_SWIG_TYPE_CACHE_SIZE 64

struct py_swig_type_cache_entry {
	const char *type;
	swig_type_info *info;
};

static struct py_swig_type_cache_entry python_swig_cache[PY_SWIG_TYPE_CACHE_SIZE];
static size_t python_swig_cache_num = 0;

/* Stand-ins for the module-lifetime state obs_python_unload touches. */
static bool mutexes_loaded = false;
static bool python_loaded_at_all = true;
static bool python_loaded = true;
static PyObject *py_obspython = NULL;
static pthread_mutex_t tick_mutex;
static pthread_mutex_t timer_mutex;

static int pthread_mutex_destroy_stub(pthread_mutex_t *mutex)
{
	(void)mutex;
	return 0;
}
#define pthread_mutex_destroy pthread_mutex_destroy_stub

static bool Py_IsInitialized(void)
{
	return true;
}

static void PyGILState_Ensure(void) {}

static void Py_Finalize(void) {}

static void obs_remove_tick_callback(void (*callback)(void *, float), void *param)
{
	(void)callback;
	(void)param;
}

static void python_tick(void *param, float seconds)
{
	(void)param;
	(void)seconds;
}

struct harness_darray {
	size_t num;
	char **array;
};
static struct harness_darray python_paths = {0, NULL};
#define da_free(v) ((void)((v).num = 0))

static void bfree(void *ptr)
{
	(void)ptr;
}

struct dstr {
	char *array;
	size_t num;
	size_t alloc;
};
static struct dstr cur_py_log_chunk;
static void dstr_free(struct dstr *str)
{
	(void)str;
}

#define SWIG_TypeQuery py_swig_type_query
#define SWIG_ConvertPtr py_swig_convert_ptr
#define SWIG_NewPointerObj py_swig_new_pointer_obj
#define SWIG_IsOK py_swig_is_ok

#include "python-swig-query-under-test.h"
#include "python-swig-py-to-under-test.h"
#include "python-swig-obs-to-py-under-test.h"
#include "python-unload-under-test.h"

#undef SWIG_TypeQuery
#undef SWIG_ConvertPtr
#undef SWIG_NewPointerObj
#undef SWIG_IsOK
#undef Py_None
#undef Py_XDECREF
#undef pthread_mutex_destroy
#undef da_free

/* ================= Lua cache tests ================= */

#define SWIG_CACHE_ITERATIONS 100000

static void test_lua_push_caches_type_query(void **state)
{
	(void)state;

	lua_script_a.script = &lua_state_a;
	current_lua_script = &lua_script_a;
	lua_script_a.swig_cache_num = 0;
	lua_query_count = 0;

	for (int i = 0; i < SWIG_CACHE_ITERATIONS; i++)
		assert_true(ls_push_libobs_obj_(&lua_state_a, "obs_source_t *", (void *)(intptr_t)i, false, NULL,
						"test", 0));

	assert_int_equal((int)lua_query_count, 1);
	assert_int_equal((int)lua_script_a.swig_cache_num, 1);
	assert_string_equal(lua_script_a.swig_cache[0].type, "obs_source_t *");
	assert_ptr_equal(lua_script_a.swig_cache[0].info, &swig_fake_type);
}

static void test_lua_get_caches_type_query(void **state)
{
	(void)state;

	lua_script_a.script = &lua_state_a;
	current_lua_script = &lua_script_a;
	lua_script_a.swig_cache_num = 0;
	lua_query_count = 0;

	for (int i = 0; i < SWIG_CACHE_ITERATIONS; i++) {
		void *out = NULL;
		assert_true(ls_get_libobs_obj_(&lua_state_a, "obs_data_t *", 1, &out, NULL, "test", 0));
	}

	assert_int_equal((int)lua_query_count, 1);
	assert_int_equal((int)lua_script_a.swig_cache_num, 1);
}

static void test_lua_cache_is_per_interpreter(void **state)
{
	(void)state;

	lua_script_a.script = &lua_state_a;
	lua_script_b.script = &lua_state_b;
	lua_script_a.swig_cache_num = 0;
	lua_script_b.swig_cache_num = 0;
	current_lua_script = &lua_script_a;
	lua_query_count = 0;

	/* Warm interpreter A. */
	assert_true(ls_push_libobs_obj_(&lua_state_a, "obs_source_t *", NULL, false, NULL, "test", 0));
	assert_int_equal((int)lua_query_count, 1);
	assert_int_equal((int)lua_script_a.swig_cache_num, 1);
	assert_int_equal((int)lua_script_b.swig_cache_num, 0);

	/* Interpreter B has its own cache: first query misses. */
	current_lua_script = &lua_script_b;
	assert_true(ls_push_libobs_obj_(&lua_state_b, "obs_source_t *", NULL, false, NULL, "test", 0));
	assert_int_equal((int)lua_query_count, 2);
	assert_int_equal((int)lua_script_b.swig_cache_num, 1);

	/* A's cached entry is still usable when A is current again. */
	current_lua_script = &lua_script_a;
	assert_true(ls_push_libobs_obj_(&lua_state_a, "obs_source_t *", NULL, false, NULL, "test", 0));
	assert_int_equal((int)lua_query_count, 2);

	/* No current script: fall back to uncached queries, never cache. */
	current_lua_script = NULL;
	assert_true(ls_push_libobs_obj_(&lua_state_a, "obs_source_t *", NULL, false, NULL, "test", 0));
	assert_int_equal((int)lua_query_count, 3);
	assert_int_equal((int)lua_script_a.swig_cache_num, 1);

	/* A different interpreter is current: uncached, and A's cache untouched. */
	current_lua_script = &lua_script_b;
	assert_true(ls_push_libobs_obj_(&lua_state_a, "obs_source_t *", NULL, false, NULL, "test", 0));
	assert_int_equal((int)lua_query_count, 4);
	assert_int_equal((int)lua_script_a.swig_cache_num, 1);
	assert_int_equal((int)lua_script_b.swig_cache_num, 1);
}

/* ================= Lua reload tests ================= */

static void test_lua_reload_same_wrapper_queries_fresh(void **state)
{
	(void)state;

	pthread_mutex_init(&lua_script_a.mutex, NULL);
	lua_script_a.script = &lua_state_a;
	lua_script_a.swig_cache_num = 0;
	current_lua_script = &lua_script_a;
	lua_query_count = 0;
	remove_callback_count = 0;

	/* A callback chain so the extracted section exercises removal too. */
	static struct lua_obs_callback cb0;
	static struct lua_obs_callback cb1;
	cb0.base.next = &cb1.base;
	cb1.base.next = NULL;
	lua_script_a.first_callback = &cb0.base;

	/* Warm interpreter A through the wrapper. */
	assert_true(ls_push_libobs_obj_(&lua_state_a, "obs_source_t *", NULL, false, NULL, "test", 0));
	assert_int_equal((int)lua_query_count, 1);
	assert_int_equal((int)lua_script_a.swig_cache_num, 1);

	/* Unload: the extracted production section removes the callbacks and
	 * clears the cache under the script mutex before the close. */
	lua_unload_section(&lua_script_a);
	assert_int_equal((int)lua_script_a.swig_cache_num, 0);
	assert_int_equal((int)remove_callback_count, 2);

	/* Attach a fresh interpreter B to the same wrapper: load_lua_script
	 * assigns data->script once the new state is running. */
	lua_script_a.script = &lua_state_b;
	current_lua_script = &lua_script_a;
	lua_query_count = 0;

	/* The first query against B must hit SWIG_TypeQuery, not A's cache. */
	assert_true(ls_push_libobs_obj_(&lua_state_b, "obs_source_t *", NULL, false, NULL, "test", 0));
	assert_int_equal((int)lua_query_count, 1);
	assert_int_equal((int)lua_script_a.swig_cache_num, 1);
	assert_string_equal(lua_script_a.swig_cache[0].type, "obs_source_t *");

	lua_script_a.first_callback = NULL;
	pthread_mutex_destroy(&lua_script_a.mutex);
}

static void test_lua_failed_load_clears_cache(void **state)
{
	(void)state;

	pthread_mutex_init(&lua_script_a.mutex, NULL);
	lua_script_a.script = &lua_state_a;
	lua_script_a.swig_cache_num = 0;
	current_lua_script = &lua_script_a;
	lua_query_count = 0;
	lua_close_count = 0;

	assert_true(ls_push_libobs_obj_(&lua_state_a, "obs_source_t *", NULL, false, NULL, "test", 0));
	assert_int_equal((int)lua_script_a.swig_cache_num, 1);

	/* A failed load closes the half-initialized state; no descriptor from
	 * it may remain reusable. The fail path runs holding the script mutex. */
	pthread_mutex_lock(&lua_script_a.mutex);
	lua_load_fail_section(&lua_script_a, &lua_state_a, false);
	assert_int_equal((int)lua_script_a.swig_cache_num, 0);
	assert_int_equal((int)lua_close_count, 1);

	pthread_mutex_destroy(&lua_script_a.mutex);
}

/* ================= Lua enum tests ================= */

static void test_lua_enum_uses_counter_not_rawlen(void **state)
{
	(void)state;

	lua_script_a.script = &lua_state_a;
	current_lua_script = &lua_script_a;
	lua_script_a.swig_cache_num = 0;
	lua_query_count = 0;
	lua_rawlen_count = 0;
	lua_rawseti_count = 0;
	lua_newtable_count = 0;
	source_ref_count = 0;
	enum_item_count = 5;

	assert_int_equal(enum_sources(&lua_state_a), 1);
	assert_int_equal((int)lua_rawlen_count, 0);
	assert_int_equal((int)lua_rawseti_count, 5);
	assert_int_equal(lua_rawseti_last_index, 5);
	assert_int_equal((int)lua_newtable_count, 1);
	assert_int_equal((int)source_ref_count, 5);

	enum_item_count = 3;
	lua_rawlen_count = 0;
	lua_rawseti_count = 0;
	assert_int_equal(source_enum_filters(&lua_state_a), 1);
	assert_int_equal((int)lua_rawlen_count, 0);
	assert_int_equal((int)lua_rawseti_count, 1);
	assert_int_equal(lua_rawseti_last_index, 1);

	lua_rawlen_count = 0;
	lua_rawseti_count = 0;
	assert_int_equal(scene_enum_items(&lua_state_a), 1);
	assert_int_equal((int)lua_rawlen_count, 0);
	assert_int_equal((int)lua_rawseti_count, 3);
	assert_int_equal(lua_rawseti_last_index, 3);

	lua_rawlen_count = 0;
	lua_rawseti_count = 0;
	assert_int_equal(sceneitem_group_enum_items(&lua_state_a), 1);
	assert_int_equal((int)lua_rawlen_count, 0);
	assert_int_equal((int)lua_rawseti_count, 3);
	assert_int_equal(lua_rawseti_last_index, 3);
}

/* ================= Python cache tests ================= */

static void test_python_helpers_cache_type_query(void **state)
{
	(void)state;

	python_swig_cache_num = 0;
	py_query_count = 0;

	for (int i = 0; i < SWIG_CACHE_ITERATIONS; i++) {
		PyObject *py_out = NULL;
		assert_true(libobs_to_py_("obs_source_t *", (void *)(intptr_t)i, false, &py_out, NULL, "test", 0));
	}

	assert_int_equal((int)py_query_count, 1);
	assert_int_equal((int)python_swig_cache_num, 1);

	py_query_count = 0;
	for (int i = 0; i < SWIG_CACHE_ITERATIONS; i++) {
		void *out = NULL;
		assert_true(py_to_libobs_("obs_data_t *", &py_non_none_obj, &out, NULL, "test", 0));
	}

	assert_int_equal((int)py_query_count, 1);
	assert_int_equal((int)python_swig_cache_num, 2);
}

static void test_python_unload_resets_cache(void **state)
{
	(void)state;

	python_swig_cache_num = 0;
	py_query_count = 0;
	python_loaded_at_all = true;
	python_loaded = true;

	PyObject *py_out = NULL;
	assert_true(libobs_to_py_("obs_source_t *", NULL, false, &py_out, NULL, "test", 0));
	assert_int_equal((int)python_swig_cache_num, 1);
	assert_string_equal(python_swig_cache[0].type, "obs_source_t *");

	obs_python_unload();

	assert_int_equal((int)python_swig_cache_num, 0);
	assert_false(python_loaded_at_all);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_lua_push_caches_type_query),
		cmocka_unit_test(test_lua_get_caches_type_query),
		cmocka_unit_test(test_lua_cache_is_per_interpreter),
		cmocka_unit_test(test_lua_reload_same_wrapper_queries_fresh),
		cmocka_unit_test(test_lua_failed_load_clears_cache),
		cmocka_unit_test(test_lua_enum_uses_counter_not_rawlen),
		cmocka_unit_test(test_python_helpers_cache_type_query),
		cmocka_unit_test(test_python_unload_resets_cache),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
