/******************************************************************************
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

#include "shared/obs-scripting/build/obs-scripting-lua.pch.h"

/* Defined in libobs, declared off its public header (#5906). */
extern void obs_register_source_owner(const char *type_id, const char *owner);

/* ========================================================================= */

static inline const char *get_table_string_(lua_State *script, int idx, const char *name, const char *func)
{
	const char *str = "";

	lua_pushstring(script, name);
	lua_gettable(script, idx - 1);
	if (!lua_isstring(script, -1))
		warn("%s: no item '%s' of type %s", func, name, "string");
	else
		str = cstrcache_get(lua_tostring(script, -1));
	lua_pop(script, 1);

	return str;
}

static inline int get_table_int_(lua_State *script, int idx, const char *name, const char *func)
{
	int val = 0;

	lua_pushstring(script, name);
	lua_gettable(script, idx - 1);
	val = (int)lua_tointeger(script, -1);
	lua_pop(script, 1);

	UNUSED_PARAMETER(func);

	return val;
}

static inline void get_callback_from_table_(lua_State *script, int idx, const char *name, int *p_reg_idx,
					    const char *func)
{
	*p_reg_idx = LUA_REFNIL;

	lua_pushstring(script, name);
	lua_gettable(script, idx - 1);
	if (!lua_isfunction(script, -1)) {
		if (!lua_isnil(script, -1)) {
			warn("%s: item '%s' is not a function", func, name);
		}
		lua_pop(script, 1);
	} else {
		*p_reg_idx = luaL_ref(script, LUA_REGISTRYINDEX);
	}
}

#define get_table_string(script, idx, name) get_table_string_(script, idx, name, __FUNCTION__)
#define get_table_int(script, idx, name) get_table_int_(script, idx, name, __FUNCTION__)
#define get_callback_from_table(script, idx, name, p_reg_idx) \
	get_callback_from_table_(script, idx, name, p_reg_idx, __FUNCTION__)

/* Resolve a SWIG type descriptor, caching the result per interpreter (#7458).
 * The caller holds the interpreter mutex (lock_script/lock_callback) and
 * current_lua_script is thread-local, so the cache needs no extra lock. When no
 * script is current or it belongs to a different interpreter, fall back to an
 * uncached query so correctness never depends on the cache. */
static swig_type_info *ls_query_type(lua_State *script, const char *type)
{
	struct obs_lua_script *cache = current_lua_script;

	if (cache != NULL && cache->script == script) {
		for (size_t i = 0; i < cache->swig_cache_num; i++) {
			if (strcmp(cache->swig_cache[i].type, type) == 0)
				return cache->swig_cache[i].info;
		}
	}

	swig_type_info *info = SWIG_TypeQuery(script, type);

	if (info != NULL && cache != NULL && cache->script == script &&
	    cache->swig_cache_num < SWIG_TYPE_CACHE_SIZE) {
		cache->swig_cache[cache->swig_cache_num].type = type;
		cache->swig_cache[cache->swig_cache_num].info = info;
		cache->swig_cache_num++;
	}

	return info;
}

bool ls_get_libobs_obj_(lua_State *script, const char *type, int lua_idx, void *libobs_out, const char *id,
			const char *func, int line)
{
	swig_type_info *info = ls_query_type(script, type);
	if (info == NULL) {
		warn("%s:%d: SWIG could not find type: %s%s%s", func, line, id ? id : "", id ? "::" : "", type);
		return false;
	}

	int ret = SWIG_ConvertPtr(script, lua_idx, libobs_out, info, 0);
	if (!SWIG_IsOK(ret)) {
		warn("%s:%d: SWIG failed to convert lua object to obs "
		     "object: %s%s%s",
		     func, line, id ? id : "", id ? "::" : "", type);
		return false;
	}

	return true;
}

#define ls_get_libobs_obj(type, lua_index, obs_obj) \
	ls_get_libobs_obj_(ls->script, #type " *", lua_index, obs_obj, ls->id, __FUNCTION__, __LINE__)

bool ls_push_libobs_obj_(lua_State *script, const char *type, void *libobs_in, bool ownership, const char *id,
			 const char *func, int line)
{
	swig_type_info *info = ls_query_type(script, type);
	if (info == NULL) {
		warn("%s:%d: SWIG could not find type: %s%s%s", func, line, id ? id : "", id ? "::" : "", type);
		return false;
	}

	SWIG_NewPointerObj(script, libobs_in, info, (int)ownership);
	return true;
}

#define ls_push_libobs_obj(type, obs_obj, ownership) \
	ls_push_libobs_obj_(ls->script, #type " *", obs_obj, ownership, ls->id, __FUNCTION__, __LINE__)

/* ========================================================================= */

struct obs_lua_data;

/* #7458: bit positions of the obs_lua_source func_* refs, in struct order.
 * defined_funcs_mask mirrors which callbacks a script defined so the hot
 * video/graphics entry points can skip definition_mutex without locking. */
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

	/* #7458: lock-free mirror of which func_* refs are defined. Updated under
	 * definition_mutex on register/reload/unload; read lock-free at the entry
	 * of video_tick/video_render/get_width/get_height. */
	volatile long defined_funcs_mask;

	pthread_mutex_t definition_mutex;
	struct obs_scripting_source_registration registration;
	struct obs_lua_data *first_source;

	struct obs_lua_source *next;
	struct obs_lua_source **p_prev_next;
};

static long lua_source_defined_funcs_mask(const struct obs_lua_source *ls)
{
	long mask = 0;

	if (ls->func_create != LUA_REFNIL)
		mask |= 1L << lua_func_bit_create;
	if (ls->func_destroy != LUA_REFNIL)
		mask |= 1L << lua_func_bit_destroy;
	if (ls->func_get_width != LUA_REFNIL)
		mask |= 1L << lua_func_bit_get_width;
	if (ls->func_get_height != LUA_REFNIL)
		mask |= 1L << lua_func_bit_get_height;
	if (ls->func_get_defaults != LUA_REFNIL)
		mask |= 1L << lua_func_bit_get_defaults;
	if (ls->func_get_properties != LUA_REFNIL)
		mask |= 1L << lua_func_bit_get_properties;
	if (ls->func_update != LUA_REFNIL)
		mask |= 1L << lua_func_bit_update;
	if (ls->func_activate != LUA_REFNIL)
		mask |= 1L << lua_func_bit_activate;
	if (ls->func_deactivate != LUA_REFNIL)
		mask |= 1L << lua_func_bit_deactivate;
	if (ls->func_show != LUA_REFNIL)
		mask |= 1L << lua_func_bit_show;
	if (ls->func_hide != LUA_REFNIL)
		mask |= 1L << lua_func_bit_hide;
	if (ls->func_video_tick != LUA_REFNIL)
		mask |= 1L << lua_func_bit_video_tick;
	if (ls->func_video_render != LUA_REFNIL)
		mask |= 1L << lua_func_bit_video_render;
	if (ls->func_save != LUA_REFNIL)
		mask |= 1L << lua_func_bit_save;
	if (ls->func_load != LUA_REFNIL)
		mask |= 1L << lua_func_bit_load;

	return mask;
}

extern pthread_mutex_t lua_source_def_mutex;
struct obs_lua_source *first_source_def = NULL;

struct obs_lua_data {
	obs_source_t *source;
	struct obs_lua_source *ls;
	int lua_data_ref;

	/* last size the script returned, see lock_in_graphics() */
	uint32_t width;
	uint32_t height;

	struct obs_lua_data *next;
	struct obs_lua_data **p_prev_next;
};

#define call_func(name, args, rets) call_func_(ls->script, ls->func_##name, args, rets, #name, ls->display_name)
#define have_func(name) (ls->func_##name != LUA_REFNIL)
#define ls_push_data() lua_rawgeti(ls->script, LUA_REGISTRYINDEX, ld->lua_data_ref)
#define ls_pop(count) lua_pop(ls->script, count)
#define lock_script()                                              \
	struct obs_lua_script *__data = ls->data;                  \
	struct obs_lua_script *__prev_script = current_lua_script; \
	current_lua_script = __data;                               \
	pthread_mutex_lock(&__data->mutex);
#define unlock_script()                       \
	pthread_mutex_unlock(&__data->mutex); \
	current_lua_script = __prev_script;

/* The graphics thread calls get_width, get_height and video_render with the
 * graphics context held, and then needs the definition and script locks.
 * Lua code running on another thread holds those locks, so if it calls
 * obs_enter_graphics() at the same time, both threads wait for each other
 * forever (obsproject/obs-studio#6674). Even without a graphics waiter, a
 * busy script must not stall rendering (#1275). With the graphics context
 * held, try once and let the caller use cached dimensions or skip rendering
 * until a later call. Never sleep or wait while holding that context. */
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

static int obs_lua_enter_graphics(lua_State *script)
{
	obs_enter_graphics();

	UNUSED_PARAMETER(script);
	return 0;
}

static const char *obs_lua_source_get_name(void *type_data)
{
	struct obs_lua_source *ls = type_data;
	return ls->display_name;
}

static void *obs_lua_source_create(obs_data_t *settings, obs_source_t *source)
{
	struct obs_lua_source *ls = obs_source_get_type_data(source);
	struct obs_lua_data *data = NULL;

	pthread_mutex_lock(&ls->definition_mutex);
	if (!ls->script)
		goto fail;
	if (!have_func(create))
		goto fail;

	lock_script();

	ls_push_libobs_obj(obs_data_t, settings, false);
	ls_push_libobs_obj(obs_source_t, source, false);
	call_func(create, 2, 1);

	int lua_data_ref = luaL_ref(ls->script, LUA_REGISTRYINDEX);
	if (lua_data_ref != LUA_REFNIL) {
		data = bmalloc(sizeof(*data));
		data->source = source;
		data->ls = ls;
		data->lua_data_ref = lua_data_ref;
		data->width = 0;
		data->height = 0;
	}

	unlock_script();

	if (data) {
		struct obs_lua_data *next = ls->first_source;
		data->next = next;
		data->p_prev_next = &ls->first_source;
		if (next)
			next->p_prev_next = &data->next;
		ls->first_source = data;
	}

fail:
	pthread_mutex_unlock(&ls->definition_mutex);
	return data;
}

static void call_destroy(struct obs_lua_data *ld)
{
	struct obs_lua_source *ls = ld->ls;

	ls_push_data();
	call_func(destroy, 1, 0);
	luaL_unref(ls->script, LUA_REGISTRYINDEX, ld->lua_data_ref);
	ld->lua_data_ref = LUA_REFNIL;
}

static void obs_lua_source_destroy(void *data)
{
	struct obs_lua_data *ld = data;
	struct obs_lua_source *ls = ld->ls;
	struct obs_lua_data *next;

	pthread_mutex_lock(&ls->definition_mutex);
	if (!ls->script)
		goto fail;
	if (!have_func(destroy))
		goto fail;

	lock_script();
	call_destroy(ld);
	unlock_script();

fail:
	next = ld->next;
	*ld->p_prev_next = next;
	if (next)
		next->p_prev_next = ld->p_prev_next;

	bfree(data);
	pthread_mutex_unlock(&ls->definition_mutex);
}

static uint32_t obs_lua_source_get_width(void *data)
{
	struct obs_lua_data *ld = data;
	struct obs_lua_source *ls = ld->ls;
	uint32_t width = 0;

	/* #7458: a script that never defined get_width skips the lock entirely.
	 * Return the local zero, matching the old uncontended missing-function
	 * path: instances keep dimensions from an earlier definition across a
	 * reload (undef_source_type retains them), so the cached value is not
	 * equivalent here. */
	if (!(os_atomic_load_long(&ls->defined_funcs_mask) & (1L << lua_func_bit_get_width)))
		return 0;

	if (!lock_in_graphics(&ls->definition_mutex))
		return ld->width;
	if (!ls->script)
		goto fail;
	if (!have_func(get_width))
		goto fail;

	lock_script_in_graphics(skip);

	ls_push_data();
	if (call_func(get_width, 1, 1)) {
		width = (uint32_t)lua_tointeger(ls->script, -1);
		ls_pop(1);
	}
	ld->width = width;

	unlock_script();

fail:
	pthread_mutex_unlock(&ls->definition_mutex);
	return width;

skip:
	pthread_mutex_unlock(&ls->definition_mutex);
	return ld->width;
}

static uint32_t obs_lua_source_get_height(void *data)
{
	struct obs_lua_data *ld = data;
	struct obs_lua_source *ls = ld->ls;
	uint32_t height = 0;

	/* #7458: a script that never defined get_height skips the lock entirely.
	 * Return the local zero, matching the old uncontended missing-function
	 * path: instances keep dimensions from an earlier definition across a
	 * reload (undef_source_type retains them), so the cached value is not
	 * equivalent here. */
	if (!(os_atomic_load_long(&ls->defined_funcs_mask) & (1L << lua_func_bit_get_height)))
		return 0;

	if (!lock_in_graphics(&ls->definition_mutex))
		return ld->height;
	if (!ls->script)
		goto fail;
	if (!have_func(get_height))
		goto fail;

	lock_script_in_graphics(skip);

	ls_push_data();
	if (call_func(get_height, 1, 1)) {
		height = (uint32_t)lua_tointeger(ls->script, -1);
		ls_pop(1);
	}
	ld->height = height;

	unlock_script();

fail:
	pthread_mutex_unlock(&ls->definition_mutex);
	return height;

skip:
	pthread_mutex_unlock(&ls->definition_mutex);
	return ld->height;
}

static void obs_lua_source_get_defaults(void *type_data, obs_data_t *settings)
{
	struct obs_lua_source *ls = type_data;

	pthread_mutex_lock(&ls->definition_mutex);
	if (!ls->script)
		goto fail;
	if (!have_func(get_defaults))
		goto fail;

	lock_script();

	ls_push_libobs_obj(obs_data_t, settings, false);
	call_func(get_defaults, 1, 0);

	unlock_script();

fail:
	pthread_mutex_unlock(&ls->definition_mutex);
}

static obs_properties_t *obs_lua_source_get_properties(void *data)
{
	struct obs_lua_data *ld = data;
	struct obs_lua_source *ls = ld->ls;
	obs_properties_t *props = NULL;

	pthread_mutex_lock(&ls->definition_mutex);
	if (!ls->script)
		goto fail;
	if (!have_func(get_properties))
		goto fail;

	lock_script();

	ls_push_data();
	if (call_func(get_properties, 1, 1)) {
		ls_get_libobs_obj(obs_properties_t, -1, &props);
		ls_pop(1);
	}

	unlock_script();

fail:
	pthread_mutex_unlock(&ls->definition_mutex);
	return props;
}

static void obs_lua_source_update(void *data, obs_data_t *settings)
{
	struct obs_lua_data *ld = data;
	struct obs_lua_source *ls = ld->ls;

	pthread_mutex_lock(&ls->definition_mutex);
	if (!ls->script)
		goto fail;
	if (!have_func(update))
		goto fail;

	lock_script();

	ls_push_data();
	ls_push_libobs_obj(obs_data_t, settings, false);
	call_func(update, 2, 0);

	unlock_script();

fail:
	pthread_mutex_unlock(&ls->definition_mutex);
}

#define DEFINE_VOID_DATA_CALLBACK(name)               \
	static void obs_lua_source_##name(void *data) \
	{                                             \
		struct obs_lua_data *ld = data;       \
		struct obs_lua_source *ls = ld->ls;   \
		if (!have_func(name))                 \
			return;                       \
		lock_script();                        \
		ls_push_data();                       \
		call_func(name, 1, 0);                \
		unlock_script();                      \
	}
DEFINE_VOID_DATA_CALLBACK(activate)
DEFINE_VOID_DATA_CALLBACK(deactivate)
DEFINE_VOID_DATA_CALLBACK(show)
DEFINE_VOID_DATA_CALLBACK(hide)
#undef DEFINE_VOID_DATA_CALLBACK

static void obs_lua_source_video_tick(void *data, float seconds)
{
	struct obs_lua_data *ld = data;
	struct obs_lua_source *ls = ld->ls;

	/* #7458: a script that never defined video_tick skips the lock entirely. */
	if (!(os_atomic_load_long(&ls->defined_funcs_mask) & (1L << lua_func_bit_video_tick)))
		return;

	pthread_mutex_lock(&ls->definition_mutex);
	if (!ls->script)
		goto fail;
	if (!have_func(video_tick))
		goto fail;

	lock_script();

	ls_push_data();
	lua_pushnumber(ls->script, (double)seconds);
	call_func(video_tick, 2, 0);

	unlock_script();

fail:
	pthread_mutex_unlock(&ls->definition_mutex);
}

static void obs_lua_source_video_render(void *data, gs_effect_t *effect)
{
	struct obs_lua_data *ld = data;
	struct obs_lua_source *ls = ld->ls;

	/* #7458: a script that never defined video_render skips the lock entirely. */
	if (!(os_atomic_load_long(&ls->defined_funcs_mask) & (1L << lua_func_bit_video_render)))
		return;

	if (!lock_in_graphics(&ls->definition_mutex))
		return;
	if (!ls->script)
		goto fail;
	if (!have_func(video_render))
		goto fail;

	lock_script_in_graphics(fail);

	ls_push_data();
	ls_push_libobs_obj(gs_effect_t, effect, false);
	call_func(video_render, 2, 0);

	unlock_script();

fail:
	pthread_mutex_unlock(&ls->definition_mutex);
}

static void obs_lua_source_save(void *data, obs_data_t *settings)
{
	struct obs_lua_data *ld = data;
	struct obs_lua_source *ls = ld->ls;

	pthread_mutex_lock(&ls->definition_mutex);
	if (!ls->script)
		goto fail;
	if (!have_func(save))
		goto fail;

	lock_script();

	ls_push_data();
	ls_push_libobs_obj(obs_data_t, settings, false);
	call_func(save, 2, 0);

	unlock_script();

fail:
	pthread_mutex_unlock(&ls->definition_mutex);
}

static void obs_lua_source_load(void *data, obs_data_t *settings)
{
	struct obs_lua_data *ld = data;
	struct obs_lua_source *ls = ld->ls;

	pthread_mutex_lock(&ls->definition_mutex);
	if (!ls->script)
		goto fail;
	if (!have_func(load))
		goto fail;

	lock_script();

	ls_push_data();
	ls_push_libobs_obj(obs_data_t, settings, false);
	call_func(load, 2, 0);

	unlock_script();

fail:
	pthread_mutex_unlock(&ls->definition_mutex);
}

static void source_type_unload(struct obs_lua_source *ls)
{
#define unref(name)                                      \
	luaL_unref(ls->script, LUA_REGISTRYINDEX, name); \
	name = LUA_REFNIL

	unref(ls->func_create);
	unref(ls->func_destroy);
	unref(ls->func_get_width);
	unref(ls->func_get_height);
	unref(ls->func_get_defaults);
	unref(ls->func_get_properties);
	unref(ls->func_update);
	unref(ls->func_activate);
	unref(ls->func_deactivate);
	unref(ls->func_show);
	unref(ls->func_hide);
	unref(ls->func_video_tick);
	unref(ls->func_video_render);
	unref(ls->func_save);
	unref(ls->func_load);
#undef unref

	/* #7458: every callback is now undefined; clear the lock-free mask so the
	 * hot entry points skip their locks (called under definition_mutex). */
	os_atomic_store_long(&ls->defined_funcs_mask, 0);
}

static void obs_lua_source_free_type_data(void *type_data)
{
	struct obs_lua_source *ls = type_data;

	pthread_mutex_lock(&ls->definition_mutex);

	/* A refusal inside obs_register_source(): the caller frees it. */
	if (obs_scripting_source_free_deferred(&ls->registration)) {
		pthread_mutex_unlock(&ls->definition_mutex);
		return;
	}

	if (ls->script) {
		lock_script();
		source_type_unload(ls);
		unlock_script();
		ls->script = NULL;
	}

	pthread_mutex_unlock(&ls->definition_mutex);
	pthread_mutex_destroy(&ls->definition_mutex);
	bfree(ls);
}

EXPORT void obs_enable_source_type(const char *name, bool enable);

static inline struct obs_lua_source *find_existing(const char *id)
{
	struct obs_lua_source *existing = NULL;

	pthread_mutex_lock(&lua_source_def_mutex);
	struct obs_lua_source *ls = first_source_def;
	while (ls) {
		/* can compare pointers here due to string table */
		if (ls->id == id) {
			existing = ls;
			break;
		}

		ls = ls->next;
	}
	pthread_mutex_unlock(&lua_source_def_mutex);

	return existing;
}

static int obs_lua_register_source(lua_State *script)
{
	struct obs_lua_source new_def = {0};
	struct obs_lua_source *existing = NULL;
	struct obs_lua_source *v = NULL;
	struct obs_source_info info = {0};
	const char *id;

	if (!verify_args1(script, is_table))
		goto fail;

	id = get_table_string(script, -1, "id");
	if (!id || !*id)
		goto fail;

	/* redefinition */
	existing = find_existing(id);
	if (existing) {
		if (existing->script) {
			existing = NULL;
			goto fail;
		}

		pthread_mutex_lock(&existing->definition_mutex);
	}

	v = existing ? existing : &new_def;

	v->script = script;
	v->id = id;

	info.id = v->id;
	info.type = (enum obs_source_type)get_table_int(script, -1, "type");

	info.output_flags = (uint32_t)get_table_int(script, -1, "output_flags");

	lua_pushstring(script, "get_name");
	lua_gettable(script, -2);
	if (lua_pcall(script, 0, 1, 0) == 0) {
		v->display_name = cstrcache_get(lua_tostring(script, -1));
		lua_pop(script, 1);
	}

	if (!v->display_name || !*v->display_name || !*info.id || !info.output_flags)
		goto fail;

#define get_callback(val)                                                  \
	do {                                                               \
		get_callback_from_table(script, -1, #val, &v->func_##val); \
		info.val = obs_lua_source_##val;                           \
	} while (false)

	get_callback(create);
	get_callback(destroy);
	get_callback(get_width);
	get_callback(get_height);
	get_callback(get_properties);
	get_callback(update);
	get_callback(activate);
	get_callback(deactivate);
	get_callback(show);
	get_callback(hide);
	get_callback(video_tick);
	get_callback(video_render);
	get_callback(save);
	get_callback(load);
#undef get_callback

	get_callback_from_table(script, -1, "get_defaults", &v->func_get_defaults);

	/* #7458: publish the presence mask under definition_mutex (held for the
	 * redefinition path; the new path is still stack-local here). */
	os_atomic_store_long(&v->defined_funcs_mask, lua_source_defined_funcs_mask(v));

	if (!existing) {
		new_def.data = current_lua_script;

		pthread_mutex_init_recursive(&new_def.definition_mutex);

		v = bmemdup(&new_def, sizeof(new_def));
		info.type_data = v;
		info.free_type_data = obs_lua_source_free_type_data;
		info.get_name = obs_lua_source_get_name;
		info.get_defaults2 = obs_lua_source_get_defaults;

		/* A refused type (an id a plugin already registered, a type or
		 * flags libobs rejects) is still ours: free it, and neither list
		 * it nor name the script as the id's owner (#6507). */
		if (!obs_scripting_register_source(&info, &v->definition_mutex, &v->registration)) {
			warn("obs_register_source: source type '%s' was refused", info.id);
			obs_lua_source_free_type_data(v);
			goto fail;
		}

		obs_module_add_source(obs_current_module(), info.id);

		/* Name the script in the source profiler instead of
		 * frontend-tools, which owns the module list entry (#5906). */
		if (current_lua_script && current_lua_script->base.file.array[0]) {
			struct dstr owner = {0};
			dstr_cat(&owner, "script ");
			dstr_cat(&owner, current_lua_script->base.file.array);
			obs_register_source_owner(info.id, owner.array);
			dstr_free(&owner);
		}

		pthread_mutex_lock(&lua_source_def_mutex);

		struct obs_lua_source *next = first_source_def;
		v->next = next;
		if (next)
			next->p_prev_next = &v->next;
		v->p_prev_next = &first_source_def;
		first_source_def = v;

		pthread_mutex_unlock(&lua_source_def_mutex);
	} else {
		existing->script = script;
		existing->data = current_lua_script;
		obs_enable_source_type(id, true);

		struct obs_lua_data *ld = v->first_source;
		while (ld) {
			struct obs_lua_source *ls = v;

			if (have_func(create)) {
				obs_source_t *source = ld->source;
				obs_data_t *settings = obs_source_get_settings(source);

				ls_push_libobs_obj(obs_data_t, settings, false);
				ls_push_libobs_obj(obs_source_t, source, false);
				call_func(create, 2, 1);

				ld->lua_data_ref = luaL_ref(ls->script, LUA_REGISTRYINDEX);
				obs_data_release(settings);
			}

			ld = ld->next;
		}
	}

fail:
	if (existing) {
		pthread_mutex_unlock(&existing->definition_mutex);
	}
	return 0;
}

/* ========================================================================= */

void add_lua_source_functions(lua_State *script)
{
	lua_getglobal(script, "obslua");

	lua_pushstring(script, "obs_register_source");
	lua_pushcfunction(script, obs_lua_register_source);
	lua_rawset(script, -3);

	lua_pushstring(script, "obs_enter_graphics");
	lua_pushcfunction(script, obs_lua_enter_graphics);
	lua_rawset(script, -3);

	lua_pop(script, 1);
}

static inline void undef_source_type(struct obs_lua_script *data, struct obs_lua_source *ls)
{
	pthread_mutex_lock(&ls->definition_mutex);
	pthread_mutex_lock(&data->mutex);

	obs_enable_source_type(ls->id, false);

	struct obs_lua_data *ld = ls->first_source;
	while (ld) {
		call_destroy(ld);
		ld = ld->next;
	}

	source_type_unload(ls);
	ls->script = NULL;

	pthread_mutex_unlock(&data->mutex);
	pthread_mutex_unlock(&ls->definition_mutex);
}

void undef_lua_script_sources(struct obs_lua_script *data)
{
	pthread_mutex_lock(&lua_source_def_mutex);

	struct obs_lua_source *def = first_source_def;
	while (def) {
		if (def->script == data->script)
			undef_source_type(data, def);
		def = def->next;
	}

	pthread_mutex_unlock(&lua_source_def_mutex);
}

/* File-local macros: keep them out of the next source of a unity build. */
#undef call_func
#undef ls_get_libobs_obj
#undef ls_push_libobs_obj

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef get_table_string
#undef get_table_int
#undef get_callback_from_table
#undef have_func
#undef ls_push_data
#undef ls_pop
#undef lock_script
#undef unlock_script
#undef lock_script_in_graphics
