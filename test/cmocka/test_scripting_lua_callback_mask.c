/* #7458: a Lua source without a defined callback must not take the
 * definition_mutex on the hot video/graphics callbacks. The production
 * obs_lua_source_get_width/get_height/video_tick/video_render are extracted at
 * configure time and compiled here against counting pthread_mutex_lock doubles
 * and stubbed script calls. No LuaJIT link is required; the characterization is
 * the definition_mutex acquisition count, not interpreter behaviour. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
#include <stdbool.h>
#include <stdint.h>
#include <pthread.h>

/* ---- minimal stand-ins for the scripting types ---- */

typedef struct lua_State lua_State;

#define LUA_REFNIL (-1)
#define LUA_REGISTRYINDEX 0

/* Mirrors the production enum in obs-scripting-lua-source.c.h so the extracted
 * callbacks compile against the same bit positions. */
enum lua_source_func_bit {
	lua_func_bit_create = 0,
	lua_func_bit_destroy = 1,
	lua_func_bit_get_width = 2,
	lua_func_bit_get_height = 3,
	lua_func_bit_get_defaults = 4,
	lua_func_bit_get_properties = 5,
	lua_func_bit_update = 6,
	lua_func_bit_activate = 7,
	lua_func_bit_deactivate = 8,
	lua_func_bit_show = 9,
	lua_func_bit_hide = 10,
	lua_func_bit_video_tick = 11,
	lua_func_bit_video_render = 12,
	lua_func_bit_save = 13,
	lua_func_bit_load = 14,
};

struct obs_lua_script {
	pthread_mutex_t mutex;
	lua_State *script;
};

struct obs_lua_source {
	struct obs_lua_script *data;
	lua_State *script;
	const char *id;
	const char *display_name;
	int func_create;
	int func_destroy;
	int func_get_width;
	int func_get_height;
	int func_get_defaults;
	int func_get_properties;
	int func_update;
	int func_activate;
	int func_deactivate;
	int func_show;
	int func_hide;
	int func_video_tick;
	int func_video_render;
	int func_save;
	int func_load;
	pthread_mutex_t definition_mutex;
	/* #7458: lock-free presence mask. Inert before the fix; the harness owns
	 * and sets it in both states so the extracted code compiles either way. */
	volatile long defined_funcs_mask;
};

struct obs_lua_data {
	struct obs_lua_source *ls;
	int lua_data_ref;
	uint32_t width;
	uint32_t height;
};

typedef struct gs_effect gs_effect_t;

/* ---- shared observation counters ---- */

static unsigned int lock_count;
static unsigned int call_func_count;
static unsigned int graphics_context_count;

/* ---- shared stubs used by the extracted callbacks ---- */

static struct obs_lua_script *current_lua_script;

static gs_effect_t *gs_get_context(void)
{
	graphics_context_count++;
	return NULL; /* no graphics context held: lock_in_graphics blocks */
}

static int lua_rawgeti(lua_State *script, int idx, int ref)
{
	(void)script;
	(void)idx;
	(void)ref;
	return 0;
}

static void lua_pushnumber(lua_State *script, double value)
{
	(void)script;
	(void)value;
}

static long lua_tointeger(lua_State *script, int idx)
{
	(void)script;
	(void)idx;
	return 0;
}

static void lua_pop(lua_State *script, int count)
{
	(void)script;
	(void)count;
}

static bool call_func_(lua_State *script, int reg_idx, int args, int rets, const char *func, const char *display_name)
{
	(void)script;
	(void)reg_idx;
	(void)args;
	(void)rets;
	(void)func;
	(void)display_name;
	call_func_count++;
	return true;
}

static bool ls_push_libobs_obj_(lua_State *script, const char *type, void *libobs_in, bool ownership, const char *id,
				const char *func, int line)
{
	(void)script;
	(void)type;
	(void)libobs_in;
	(void)ownership;
	(void)id;
	(void)func;
	(void)line;
	return true;
}

#ifndef UNUSED_PARAMETER
#define UNUSED_PARAMETER(x) ((void)(x))
#endif

#define call_func(name, args, rets) call_func_(ls->script, ls->func_##name, args, rets, #name, ls->display_name)
#define have_func(name) (ls->func_##name != LUA_REFNIL)
#define ls_push_data() lua_rawgeti(ls->script, LUA_REGISTRYINDEX, ld->lua_data_ref)
#define ls_pop(count) lua_pop(ls->script, count)
#define ls_push_libobs_obj(type, obs_obj, ownership) \
	ls_push_libobs_obj_(ls->script, #type " *", obs_obj, ownership, ls->id, __FUNCTION__, __LINE__)
#define lock_script()                                        \
	struct obs_lua_script *__data = ls->data;           \
	struct obs_lua_script *__prev_script = current_lua_script; \
	current_lua_script = __data;                        \
	pthread_mutex_lock(&__data->mutex);
#define unlock_script()                      \
	pthread_mutex_unlock(&__data->mutex);    \
	current_lua_script = __prev_script;

static int test_lock(pthread_mutex_t *mutex)
{
	lock_count++;
	return pthread_mutex_lock(mutex);
}

static int test_unlock(pthread_mutex_t *mutex)
{
	return pthread_mutex_unlock(mutex);
}

static int test_trylock(pthread_mutex_t *mutex)
{
	lock_count++;
	return pthread_mutex_trylock(mutex);
}

static long test_atomic_load(const volatile long *value)
{
	return *value;
}

#define pthread_mutex_lock test_lock
#define pthread_mutex_unlock test_unlock
#define pthread_mutex_trylock test_trylock
#define os_atomic_load_long test_atomic_load

/* Production graphics-lock helpers (#6674/#1275), copied verbatim from the
 * source under test. gs_get_context() returns NULL here, so lock_in_graphics
 * takes the blocking path and the counting doubles observe it. Defined after
 * the pthread_mutex_lock double so its body is counted too. */
static bool lock_in_graphics(pthread_mutex_t *mutex)
{
	if (!gs_get_context()) {
		pthread_mutex_lock(mutex);
		return true;
	}

	return pthread_mutex_trylock(mutex) == 0;
}

#define lock_script_in_graphics(skip)                              \
	struct obs_lua_script *__data = ls->data;                  \
	if (!lock_in_graphics(&__data->mutex))                     \
		goto skip;                                         \
	struct obs_lua_script *__prev_script = current_lua_script; \
	current_lua_script = __data;

#include "lua-source-get_width-under-test.h"
#include "lua-source-get_height-under-test.h"
#include "lua-source-video_tick-under-test.h"
#include "lua-source-video_render-under-test.h"
#include "lua-source-defined_funcs_mask-under-test.h"

#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef pthread_mutex_trylock
#undef os_atomic_load_long

/* ---- fixtures ---- */

#define CALLBACK_TICKS 100000

static int setup(void **state)
{
	(void)state;
	lock_count = call_func_count = graphics_context_count = 0;
	current_lua_script = NULL;
	return 0;
}

/* ---- tests ---- */

static void video_tick_without_callback_takes_no_locks(void **state)
{
	(void)state;
	struct obs_lua_script script = {0};
	assert_int_equal(pthread_mutex_init(&script.mutex, NULL), 0);

	struct obs_lua_source ls = {0};
	ls.script = (lua_State *)1;
	ls.data = &script;
	ls.func_video_tick = LUA_REFNIL; /* undefined */
	assert_int_equal(pthread_mutex_init(&ls.definition_mutex, NULL), 0);

	struct obs_lua_data ld = {0};
	ld.ls = &ls;

	for (int i = 0; i < CALLBACK_TICKS; i++)
		obs_lua_source_video_tick(&ld, 1.0f);

	assert_int_equal(lock_count, 0);
	assert_int_equal(call_func_count, 0);
	pthread_mutex_destroy(&ls.definition_mutex);
	pthread_mutex_destroy(&script.mutex);
}

static void video_render_without_callback_takes_no_locks(void **state)
{
	(void)state;
	struct obs_lua_script script = {0};
	assert_int_equal(pthread_mutex_init(&script.mutex, NULL), 0);

	struct obs_lua_source ls = {0};
	ls.script = (lua_State *)1;
	ls.data = &script;
	ls.func_video_render = LUA_REFNIL; /* undefined */
	assert_int_equal(pthread_mutex_init(&ls.definition_mutex, NULL), 0);

	struct obs_lua_data ld = {0};
	ld.ls = &ls;

	for (int i = 0; i < CALLBACK_TICKS; i++)
		obs_lua_source_video_render(&ld, NULL);

	assert_int_equal(lock_count, 0);
	assert_int_equal(call_func_count, 0);
	pthread_mutex_destroy(&ls.definition_mutex);
	pthread_mutex_destroy(&script.mutex);
}

static void get_width_without_callback_takes_no_locks(void **state)
{
	(void)state;
	struct obs_lua_source ls = {0};
	ls.script = (lua_State *)1;
	ls.func_get_width = LUA_REFNIL; /* undefined */
	assert_int_equal(pthread_mutex_init(&ls.definition_mutex, NULL), 0);

	struct obs_lua_data ld = {0};
	ld.ls = &ls;
	/* Seed a nonzero cached dimension: after a reload the instance keeps the
	 * width an earlier definition computed, so the absent-callback fast path
	 * must return the local zero (the old uncontended result), not the cache. */
	ld.width = 1920;

	uint32_t result = 0;
	for (int i = 0; i < CALLBACK_TICKS; i++)
		result = obs_lua_source_get_width(&ld);

	assert_int_equal(result, 0);
	assert_int_equal(lock_count, 0);
	assert_int_equal(call_func_count, 0);
	pthread_mutex_destroy(&ls.definition_mutex);
}

static void get_height_without_callback_takes_no_locks(void **state)
{
	(void)state;
	struct obs_lua_source ls = {0};
	ls.script = (lua_State *)1;
	ls.func_get_height = LUA_REFNIL; /* undefined */
	assert_int_equal(pthread_mutex_init(&ls.definition_mutex, NULL), 0);

	struct obs_lua_data ld = {0};
	ld.ls = &ls;
	/* Seed a nonzero cached dimension: after a reload the instance keeps the
	 * height an earlier definition computed, so the absent-callback fast path
	 * must return the local zero (the old uncontended result), not the cache. */
	ld.height = 1080;

	uint32_t result = 0;
	for (int i = 0; i < CALLBACK_TICKS; i++)
		result = obs_lua_source_get_height(&ld);

	assert_int_equal(result, 0);
	assert_int_equal(lock_count, 0);
	assert_int_equal(call_func_count, 0);
	pthread_mutex_destroy(&ls.definition_mutex);
}

static void video_tick_with_callback_still_fires(void **state)
{
	(void)state;
	struct obs_lua_script script = {0};
	assert_int_equal(pthread_mutex_init(&script.mutex, NULL), 0);

	struct obs_lua_source ls = {0};
	ls.script = (lua_State *)1;
	ls.data = &script;
	ls.func_video_tick = 5; /* defined */
	/* The register path publishes the mask under definition_mutex; mirror that
	 * here with the production helper so the hot entry point sees the bit. */
	ls.defined_funcs_mask = lua_source_defined_funcs_mask(&ls);
	assert_int_equal(pthread_mutex_init(&ls.definition_mutex, NULL), 0);

	struct obs_lua_data ld = {0};
	ld.ls = &ls;

	obs_lua_source_video_tick(&ld, 1.0f);
	assert_int_equal(call_func_count, 1);
	pthread_mutex_destroy(&ls.definition_mutex);
	pthread_mutex_destroy(&script.mutex);
}

static void defined_funcs_mask_reflects_defined_callbacks(void **state)
{
	(void)state;
	struct obs_lua_source ls = {0};

	/* Undefined means LUA_REFNIL, not 0: start from a fully-undefined source. */
	ls.func_create = LUA_REFNIL;
	ls.func_destroy = LUA_REFNIL;
	ls.func_get_width = LUA_REFNIL;
	ls.func_get_height = LUA_REFNIL;
	ls.func_get_defaults = LUA_REFNIL;
	ls.func_get_properties = LUA_REFNIL;
	ls.func_update = LUA_REFNIL;
	ls.func_activate = LUA_REFNIL;
	ls.func_deactivate = LUA_REFNIL;
	ls.func_show = LUA_REFNIL;
	ls.func_hide = LUA_REFNIL;
	ls.func_video_tick = LUA_REFNIL;
	ls.func_video_render = LUA_REFNIL;
	ls.func_save = LUA_REFNIL;
	ls.func_load = LUA_REFNIL;

	/* Nothing defined: empty mask. */
	assert_long_equal(lua_source_defined_funcs_mask(&ls), 0);

	ls.func_video_tick = 5;
	ls.func_video_render = 6;
	assert_long_equal(lua_source_defined_funcs_mask(&ls),
			  (1L << lua_func_bit_video_tick) | (1L << lua_func_bit_video_render));

	ls.func_get_width = 7;
	assert_long_equal(lua_source_defined_funcs_mask(&ls), (1L << lua_func_bit_video_tick) |
								      (1L << lua_func_bit_video_render) |
								      (1L << lua_func_bit_get_width));
}

int main(void)
{
	/* Atomic-load double is only referenced by the fixed implementation; keep
	 * it defined for a reproducible RED. */
	(void)test_atomic_load;
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup(video_tick_without_callback_takes_no_locks, setup),
		cmocka_unit_test_setup(video_render_without_callback_takes_no_locks, setup),
		cmocka_unit_test_setup(get_width_without_callback_takes_no_locks, setup),
		cmocka_unit_test_setup(get_height_without_callback_takes_no_locks, setup),
		cmocka_unit_test_setup(video_tick_with_callback_still_fires, setup),
		cmocka_unit_test_setup(defined_funcs_mask_reflects_defined_callbacks, setup),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
