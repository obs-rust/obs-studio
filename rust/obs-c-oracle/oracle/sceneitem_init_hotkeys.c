/* Tier 3: the unchanged init_hotkeys() of libobs/obs-sceneitem-init-hotkeys.c.h
 * (#7219) as oracle_sceneitem_init_hotkeys(), against the Rust export
 * obs_sceneitem_init_hotkeys_run(). Both run on the same real-layout core
 * (its two hotkey templates), scene source, scene and item and through the
 * same recording stand-ins for obs_data_get_array() (over a small map of
 * keys to binding arrays, each array counting its references),
 * obs_data_set_array(), obs_data_array_release() and
 * obs_hotkey_pair_register_source() (every argument: the source, both names
 * and descriptions, which callbacks, which data); the export goes through
 * the production adapter (libobs/obs-sceneitem-init-hotkeys-fields.c.h,
 * compiled here). Each call is logged in order; after the call the item's
 * pair, the whole map and every array's references are logged. The hotkey
 * mutex and the reference on the hotkey data (#8421) go through recording
 * stand-ins too, and the data's references are logged after the call.
 * Planted mutants of the original run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>

#if defined(_MSC_VER)
#define SIHK_TLS __declspec(thread)
#else
#define SIHK_TLS _Thread_local
#endif

#define SIHK_KEYS 8
#define SIHK_KEY_MAX 192
#define SIHK_TRACE_MAX 4096

/* `struct Script` of item_init_hotkeys_parity.rs. */
struct sihk_script {
	int64_t id;
	/* Bit 0: a legacy show binding; 1: a legacy hide binding; 2: an
	 * id-based show binding; 3: an id-based hide binding; 4: the scene
	 * source has no hotkey data. */
	uint8_t bindings;
	uint8_t pad[7];
};

struct sihk_world {
	struct obs_core core;
	struct obs_source source;
	struct obs_scene scene;
	struct obs_scene_item item;
	/* Stand-ins for the hotkey data and its arrays: never dereferenced. */
	char data_tag;
	char arrays[SIHK_KEYS];
	int refs[SIHK_KEYS];
	int data_refs;
	char keys[SIHK_KEYS][SIHK_KEY_MAX];
	int values[SIHK_KEYS];
	unsigned key_count;
	char *trace;
	size_t trace_len;
	bool overflow;
};

static SIHK_TLS struct sihk_world *current;
static SIHK_TLS struct obs_core *sihk_core;

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 1, 2)))
#endif
static void trace(const char *format, ...)
{
	struct sihk_world *w = current;
	if (w->trace_len >= SIHK_TRACE_MAX - 1) {
		w->overflow = true;
		return;
	}
	va_list args;
	va_start(args, format);
	int n = vsnprintf(w->trace + w->trace_len, SIHK_TRACE_MAX - w->trace_len, format, args);
	va_end(args);
	if (n < 0 || (size_t)n >= SIHK_TRACE_MAX - w->trace_len) {
		w->overflow = true;
		w->trace_len = SIHK_TRACE_MAX - 1;
	} else {
		w->trace_len += (size_t)n;
	}
}

static int data_index(const obs_data_t *data)
{
	if (data == (const obs_data_t *)(const void *)&current->data_tag)
		return 1;
	return data ? 9 : 0;
}

static int array_index(const obs_data_array_t *array)
{
	for (int i = 0; i < SIHK_KEYS; i++)
		if (array == (const obs_data_array_t *)(const void *)&current->arrays[i])
			return i + 1;
	return array ? 99 : 0;
}

static obs_data_array_t *array_handle(int value)
{
	return (obs_data_array_t *)(void *)&current->arrays[value - 1];
}

static int find_key(const char *key)
{
	for (unsigned i = 0; i < current->key_count; i++)
		if (strcmp(current->keys[i], key) == 0)
			return (int)i;
	return -1;
}

static void put_key(const char *key, int value)
{
	int at = find_key(key);
	if (at < 0) {
		if (current->key_count >= SIHK_KEYS || strlen(key) >= SIHK_KEY_MAX) {
			current->overflow = true;
			return;
		}
		at = (int)current->key_count++;
		snprintf(current->keys[at], SIHK_KEY_MAX, "%s", key);
	}
	current->values[at] = value;
}

static const char *text(const char *s)
{
	return s ? s : "<NULL>";
}

static obs_data_array_t *rec_get_array(obs_data_t *data, const char *name)
{
	int value = 0;
	if (data_index(data) == 1) {
		int at = find_key(name);
		if (at >= 0)
			value = current->values[at];
	}
	trace("get(%d,[%s])=%d;", data_index(data), text(name), value);
	if (!value)
		return NULL;
	current->refs[value - 1]++;
	return array_handle(value);
}

static void rec_set_array(obs_data_t *data, const char *name, obs_data_array_t *array)
{
	trace("set(%d,[%s],%d);", data_index(data), text(name), array_index(array));
	int value = array_index(array);
	if (data_index(data) == 1 && value > 0 && value <= SIHK_KEYS) {
		int at = find_key(name);
		int old = at >= 0 ? current->values[at] : 0;
		/* The data takes a reference on the new array, drops the old. */
		current->refs[value - 1]++;
		put_key(name, value);
		if (old)
			current->refs[old - 1]--;
	}
}

static void rec_array_release(obs_data_array_t *array)
{
	trace("release(%d);", array_index(array));
	int value = array_index(array);
	if (value > 0 && value <= SIHK_KEYS)
		current->refs[value - 1]--;
}

static void rec_hotkeys_lock(void)
{
	trace("lock;");
}

static void rec_hotkeys_unlock(void)
{
	trace("unlock;");
}

static void rec_data_addref(obs_data_t *data)
{
	trace("addref(%d);", data_index(data));
	if (data_index(data) == 1)
		current->data_refs++;
}

static void rec_data_release(obs_data_t *data)
{
	trace("drop(%d);", data_index(data));
	if (data_index(data) == 1)
		current->data_refs--;
}

static bool sihk_show(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed)
{
	(void)data;
	(void)id;
	(void)hotkey;
	return pressed;
}

static bool sihk_hide(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed)
{
	(void)data;
	(void)id;
	(void)hotkey;
	return !pressed;
}

static obs_hotkey_pair_id rec_register(obs_source_t *source, const char *name0, const char *description0,
				       const char *name1, const char *description1, obs_hotkey_active_func func0,
				       obs_hotkey_active_func func1, void *data0, void *data1)
{
	trace("register(%d,[%s],[%s],[%s],[%s],%d,%d,%d,%d);", source == &current->source, text(name0),
	      text(description0), text(name1), text(description1), func0 == sihk_show, func1 == sihk_hide,
	      data0 == &current->item, data1 == &current->item);
	return 4242;
}

#define obs sihk_core
#define obs_data_get_array rec_get_array
#define obs_data_set_array rec_set_array
#define obs_data_array_release rec_array_release
#define obs_data_addref rec_data_addref
#define obs_data_release rec_data_release
#define obs_hotkeys_mutex_lock rec_hotkeys_lock
#define obs_hotkeys_mutex_unlock rec_hotkeys_unlock
#define obs_hotkey_pair_register_source rec_register
#define obs_sceneitem_hotkey_show sihk_show
#define obs_sceneitem_hotkey_hide sihk_hide
#define dstr_printf oracle_dstr_printf
#define dstr_copy oracle_dstr_copy
#define dstr_replace oracle_dstr_replace

void oracle_dstr_printf(struct dstr *dst, const char *format, ...);
void oracle_dstr_copy(struct dstr *dst, const char *array);
void oracle_dstr_replace(struct dstr *str, const char *find, const char *replace);

/* The adapter; its own static wrapper is renamed so the original's keeps
 * its name. */
#define init_hotkeys fields_init_hotkeys
#include "libobs/obs-sceneitem-init-hotkeys-fields.c.h"
#undef init_hotkeys

/* The original. */
#include "libobs/obs-sceneitem-init-hotkeys.c.h"

void oracle_sceneitem_init_hotkeys(obs_scene_t *scene, obs_sceneitem_t *item, const char *name);
void oracle_sceneitem_init_hotkeys(obs_scene_t *scene, obs_sceneitem_t *item, const char *name)
{
	init_hotkeys(scene, item, name);
}

/* Planted mutants of the original, each one change. */
enum mutant {
	M_UNSIGNED_ID,
	M_HIDE_FROM_SHOW_TEMPLATE,
	M_NO_SHOW_REPLACE,
	M_REPLACE_EMPTY,
	M_SHOW_MIGRATES_TO_HIDE,
	M_NO_HIDE_MIGRATION,
	M_HIDE_LEGACY_FROM_SHOW_KEY,
	M_NO_RELEASE,
	M_RELEASE_BEFORE_SET,
	M_REGISTER_BEFORE_MIGRATION,
	M_SWAPPED_DESCRIPTIONS,
	M_SWAPPED_NAMES,
	M_NO_PAIR_STORE,
	M_LEGACY_BY_ID,
	M_EMPTY_NAME_FOR_NULL,
	M_HIDE_MIGRATION_FIRST,
	M_NO_DATA_REF,
	M_RELEASE_DATA_BEFORE_MIGRATION,
	M_COUNT,
};

static SIHK_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void migrate(obs_data_t *hotkey_data, const char *legacy, const char *target, bool release)
{
	obs_data_array_t *hotkey_array = obs_data_get_array(hotkey_data, legacy);
	if (hotkey_array) {
		if (release && MUT(M_RELEASE_BEFORE_SET))
			obs_data_array_release(hotkey_array);
		obs_data_set_array(hotkey_data, target, hotkey_array);
		if (release && !MUT(M_RELEASE_BEFORE_SET))
			obs_data_array_release(hotkey_array);
	}
}

static void mutant_entry(obs_scene_t *scene, obs_sceneitem_t *item, const char *name)
{
	if (!MUT(M_NO_DATA_REF))
		obs_hotkeys_mutex_lock();
	obs_data_t *hotkey_data = scene->source->context.hotkey_data;
	if (!MUT(M_NO_DATA_REF)) {
		obs_data_addref(hotkey_data);
		obs_hotkeys_mutex_unlock();
	}

	struct dstr show = {0};
	struct dstr hide = {0};
	struct dstr legacy = {0};
	struct dstr legacy_hide = {0};
	struct dstr show_desc = {0};
	struct dstr hide_desc = {0};

	if (MUT(M_UNSIGNED_ID)) {
		dstr_printf(&show, "libobs.show_scene_item.%" PRIu64, (uint64_t)item->id);
		dstr_printf(&hide, "libobs.hide_scene_item.%" PRIu64, (uint64_t)item->id);
	} else {
		dstr_printf(&show, "libobs.show_scene_item.%" PRIi64, item->id);
		dstr_printf(&hide, "libobs.hide_scene_item.%" PRIi64, item->id);
	}

	dstr_copy(&show_desc, obs->hotkeys.sceneitem_show);
	if (!MUT(M_NO_SHOW_REPLACE))
		dstr_replace(&show_desc, "%1", MUT(M_REPLACE_EMPTY) ? "" : name);
	dstr_copy(&hide_desc,
		  MUT(M_HIDE_FROM_SHOW_TEMPLATE) ? obs->hotkeys.sceneitem_show : obs->hotkeys.sceneitem_hide);
	dstr_replace(&hide_desc, "%1", MUT(M_REPLACE_EMPTY) ? "" : name);

	const char *legacy_name = MUT(M_EMPTY_NAME_FOR_NULL) && !name ? "" : name;
	if (MUT(M_LEGACY_BY_ID)) {
		dstr_printf(&legacy, "libobs.show_scene_item.%" PRIi64, item->id);
		dstr_printf(&legacy_hide, "libobs.hide_scene_item.%" PRIi64, item->id);
	} else {
		dstr_printf(&legacy, "libobs.show_scene_item.%s", legacy_name);
		dstr_printf(&legacy_hide, "libobs.%s_scene_item.%s", MUT(M_HIDE_LEGACY_FROM_SHOW_KEY) ? "show" : "hide",
			    legacy_name);
	}

	obs_hotkey_pair_id pair = 0;
	if (MUT(M_REGISTER_BEFORE_MIGRATION))
		pair = obs_hotkey_pair_register_source(scene->source, show.array, show_desc.array, hide.array,
						       hide_desc.array, obs_sceneitem_hotkey_show,
						       obs_sceneitem_hotkey_hide, item, item);

	if (MUT(M_RELEASE_DATA_BEFORE_MIGRATION))
		obs_data_release(hotkey_data);
	if (MUT(M_HIDE_MIGRATION_FIRST))
		migrate(hotkey_data, legacy_hide.array, hide.array, true);
	migrate(hotkey_data, legacy.array, MUT(M_SHOW_MIGRATES_TO_HIDE) ? hide.array : show.array, !MUT(M_NO_RELEASE));
	if (!MUT(M_NO_HIDE_MIGRATION) && !MUT(M_HIDE_MIGRATION_FIRST))
		migrate(hotkey_data, legacy_hide.array, hide.array, true);
	if (!MUT(M_NO_DATA_REF) && !MUT(M_RELEASE_DATA_BEFORE_MIGRATION))
		obs_data_release(hotkey_data);

	if (!MUT(M_REGISTER_BEFORE_MIGRATION)) {
		if (MUT(M_SWAPPED_DESCRIPTIONS))
			pair = obs_hotkey_pair_register_source(scene->source, show.array, hide_desc.array, hide.array,
							       show_desc.array, obs_sceneitem_hotkey_show,
							       obs_sceneitem_hotkey_hide, item, item);
		else if (MUT(M_SWAPPED_NAMES))
			pair = obs_hotkey_pair_register_source(scene->source, hide.array, show_desc.array, show.array,
							       hide_desc.array, obs_sceneitem_hotkey_show,
							       obs_sceneitem_hotkey_hide, item, item);
		else
			pair = obs_hotkey_pair_register_source(scene->source, show.array, show_desc.array, hide.array,
							       hide_desc.array, obs_sceneitem_hotkey_show,
							       obs_sceneitem_hotkey_hide, item, item);
	}
	if (!MUT(M_NO_PAIR_STORE))
		item->toggle_visibility = pair;

	dstr_free(&show);
	dstr_free(&hide);
	dstr_free(&legacy);
	dstr_free(&legacy_hide);
	dstr_free(&show_desc);
	dstr_free(&hide_desc);
}

#undef MUT
#undef dstr_replace
#undef dstr_copy
#undef dstr_printf
#undef obs_sceneitem_hotkey_hide
#undef obs_sceneitem_hotkey_show
#undef obs_hotkey_pair_register_source
#undef obs_hotkeys_mutex_unlock
#undef obs_hotkeys_mutex_lock
#undef obs_data_release
#undef obs_data_addref
#undef obs_data_array_release
#undef obs_data_set_array
#undef obs_data_get_array
#undef obs

typedef void (*init_fn)(obs_scene_t *scene, obs_sceneitem_t *item, const char *name);

unsigned oracle_sceneitem_init_hotkeys_probe(init_fn actual, const struct sihk_script *script, const char *name,
					     const char *show_template, const char *hide_template);
unsigned oracle_sceneitem_init_hotkeys_mutants(void);
unsigned oracle_sceneitem_init_hotkeys_mutant_probe(unsigned index, const struct sihk_script *script, const char *name,
						    const char *show_template, const char *hide_template);

/* The legacy key the original builds for `name`, as the C library prints it. */
static void legacy_key(char *dst, size_t size, const char *side, const char *name)
{
	struct dstr key = {0};
	oracle_dstr_printf(&key, "libobs.%s_scene_item.%s", side, name);
	snprintf(dst, size, "%s", key.array ? key.array : "");
	dstr_free(&key);
}

/* Bit 1: the trace overflowed. */
static unsigned run(char *out, init_fn init, const struct sihk_script *script, const char *name,
		    const char *show_template, const char *hide_template)
{
	struct sihk_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	current = w;
	w->trace = out;
	out[0] = 0;
	sihk_core = &w->core;
	w->core.hotkeys.sceneitem_show = show_template ? bstrdup(show_template) : NULL;
	w->core.hotkeys.sceneitem_hide = hide_template ? bstrdup(hide_template) : NULL;
	w->scene.source = &w->source;
	w->source.context.hotkey_data = (script->bindings & 16) ? NULL : (obs_data_t *)(void *)&w->data_tag;
	w->item.parent = &w->scene;
	w->item.id = script->id;
	w->item.toggle_visibility = 7;

	/* The data holds a reference on each array it maps. */
	char key[SIHK_KEY_MAX];
	if (script->bindings & 1) {
		legacy_key(key, sizeof(key), "show", name);
		put_key(key, 1);
		w->refs[0]++;
	}
	if (script->bindings & 2) {
		legacy_key(key, sizeof(key), "hide", name);
		put_key(key, 2);
		w->refs[1]++;
	}
	if (script->bindings & 4) {
		snprintf(key, sizeof(key), "libobs.show_scene_item.%lld", (long long)script->id);
		put_key(key, 3);
		w->refs[2]++;
	}
	if (script->bindings & 8) {
		snprintf(key, sizeof(key), "libobs.hide_scene_item.%lld", (long long)script->id);
		put_key(key, 4);
		w->refs[3]++;
	}

	init(&w->scene, &w->item, name);

	trace("pair=%llu;", (unsigned long long)w->item.toggle_visibility);
	for (unsigned i = 0; i < w->key_count; i++)
		trace("map[%s]=%d;", w->keys[i], w->values[i]);
	for (unsigned i = 0; i < SIHK_KEYS; i++)
		trace("refs%u=%d;", i + 1, w->refs[i]);
	trace("data_refs=%d;", w->data_refs);

	unsigned result = w->overflow ? 2u : 0u;
	bfree(w->core.hotkeys.sceneitem_show);
	bfree(w->core.hotkeys.sceneitem_hide);
	sihk_core = NULL;
	current = NULL;
	free(w);
	return result;
}

static unsigned compare(init_fn expected, init_fn actual, const struct sihk_script *script, const char *name,
			const char *show_template, const char *hide_template)
{
	char *traces = calloc(2, SIHK_TRACE_MAX);
	if (!traces)
		abort();
	unsigned result = run(traces, expected, script, name, show_template, hide_template);
	result |= run(traces + SIHK_TRACE_MAX, actual, script, name, show_template, hide_template);
	if (strcmp(traces, traces + SIHK_TRACE_MAX) != 0)
		result |= 1;
	free(traces);
	return result;
}

/* The original against the Rust export. Bit 0: the traces differ; bit 1:
 * a trace or the map overflowed. */
unsigned oracle_sceneitem_init_hotkeys_probe(init_fn actual, const struct sihk_script *script, const char *name,
					     const char *show_template, const char *hide_template)
{
	return compare(oracle_sceneitem_init_hotkeys, actual, script, name, show_template, hide_template);
}

unsigned oracle_sceneitem_init_hotkeys_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_sceneitem_init_hotkeys_mutant_probe(unsigned index, const struct sihk_script *script, const char *name,
						    const char *show_template, const char *hide_template)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result =
		compare(oracle_sceneitem_init_hotkeys, mutant_entry, script, name, show_template, hide_template);
	current_mutant = -1;
	return result;
}
