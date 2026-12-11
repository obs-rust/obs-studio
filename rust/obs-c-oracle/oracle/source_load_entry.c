/* Original obs_load_source() and obs_load_private_source() (#6581) and the
 * real-header adapters of obs-source-load-entry-fields.c.h on one recording
 * fixture. Under cargo test these adapters are the only definitions of their
 * real names, so the Rust shim reaches this fixture.
 *
 * The fixture holds a pool of saved sources (each a data handle with the
 * case's keys: which are saved and their values, its filters) and a pool of
 * real struct obs_source entries that obs_source_create_set_last_ver() hands
 * out in order, each with the case's owns_info_id, default_flags and output
 * flags, an old private settings handle and a bmalloc'd unversioned id in
 * their real fields. A data getter answers the saved value, else the key's
 * last default, else zero ("" for a string), as obs_data does; a set_bool
 * replaces the saved value. Every data, array, canvas and source call goes
 * to a recorder that appends one token to a text trace with its handles and
 * exact arguments (floats and doubles as their bits). The value rules the
 * original calls are the C reference's (oracle/source_load.c), so the Rust
 * rules are compared too. After the run the trace gets each created
 * source's unversioned id and private settings.
 *
 * The probe runs the original and a candidate on the same case and reports,
 * instead of aborting, any difference in the traces, so mutants are
 * observable.
 *
 * Excluded: a NULL source data, a NULL string from obs_data_get_string() and
 * a failed creation (the original dereferences each), outside its contract;
 * the real data, sources, canvases and filters stay unchanged Tier 2
 * (test_load_sources, test_deinterlace_mode_load,
 * test_source_monitor_only_load, ...). */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

#define LSRC_POOL 6
#define LSRC_SOURCES 16
#define LSRC_TRACE 65536
#define LSRC_TAGS 256

/* Saved keys (present bits and store slots). */
enum lsrc_key {
	LSRC_K_FILTERS,
	LSRC_K_NAME,
	LSRC_K_UUID,
	LSRC_K_ID,
	LSRC_K_VID,
	LSRC_K_SETTINGS,
	LSRC_K_HOTKEYS,
	LSRC_K_PREV_VER,
	LSRC_K_CANVAS_UUID,
	LSRC_K_VOLUME,
	LSRC_K_BALANCE,
	LSRC_K_SYNC,
	LSRC_K_MIXERS,
	LSRC_K_FLAGS,
	LSRC_K_ENABLED,
	LSRC_K_MUTED,
	LSRC_K_PTM,
	LSRC_K_PTM_DELAY,
	LSRC_K_PTT,
	LSRC_K_PTT_DELAY,
	LSRC_K_DI_MODE,
	LSRC_K_DI_ORDER,
	LSRC_K_MON_TYPE,
	LSRC_K_MON_ENABLED,
	LSRC_K_PRIVATE,
	LSRC_K_COUNT,
	LSRC_K_UNKNOWN = LSRC_K_COUNT,
};

static const char *const lsrc_keys[LSRC_K_COUNT] = {
	"filters",
	"name",
	"uuid",
	"id",
	"versioned_id",
	"settings",
	"hotkeys",
	"prev_ver",
	"canvas_uuid",
	"volume",
	"balance",
	"sync",
	"mixers",
	"flags",
	"enabled",
	"muted",
	"push-to-mute",
	"push-to-mute-delay",
	"push-to-talk",
	"push-to-talk-delay",
	"deinterlace_mode",
	"deinterlace_field_order",
	"monitoring_type",
	"monitoring_enabled",
	"private_settings",
};

/* The ids, versioned ids and canvas uuids a case picks by index. */
#define LSRC_TEXTS 7
static const char *const lsrc_texts[LSRC_TEXTS] = {"", "input", "scene", "group", "filter_v2", "canvas-found", "gone"};
static const char *const lsrc_names[LSRC_POOL] = {"src-a", "src-b", "", "src-d", "src-e", "src-f"};
static const char *const lsrc_uuids[LSRC_POOL] = {"uuid-a", "uuid-b", "uuid-c", "", "uuid-e", "uuid-f"};

/* One saved source. present: bit per lsrc_key. bools: bit per bool key. */
struct oracle_lsrc_saved {
	int64_t prev_ver;
	double volume;
	double balance;
	int64_t sync;
	int64_t mixers;
	int64_t flags;
	int64_t ptm_delay;
	int64_t ptt_delay;
	int64_t di_mode;
	int64_t di_order;
	int64_t monitoring_type;
	uint32_t present;
	uint32_t bools;
	uint8_t id;
	uint8_t vid;
	uint8_t canvas_uuid;
	uint8_t filter_count;
	uint8_t filters[LSRC_POOL];
};

/* One created source, by creation order. */
struct oracle_lsrc_created {
	uint32_t caps;
	uint32_t default_flags;
	bool owns_info_id;
};

struct oracle_lsrc_case {
	struct oracle_lsrc_saved saved[LSRC_POOL];
	struct oracle_lsrc_created created[LSRC_SOURCES];
	uint8_t root;
	bool is_private;
	bool no_main_canvas;
};

typedef obs_source_t *(*lsrc_load_fn)(obs_data_t *data);

/* A key's store on one saved source: its default, and a set_bool. */
struct lsrc_store {
	bool has_default[LSRC_K_COUNT];
	int64_t def_int[LSRC_K_COUNT];
	double def_double[LSRC_K_COUNT];
	bool has_set[LSRC_K_COUNT];
	bool set_bool[LSRC_K_COUNT];
};

struct lsrc_fixture {
	struct obs_source sources[LSRC_SOURCES];
	struct obs_core core;
	struct lsrc_store store[LSRC_POOL];
	char tags[LSRC_TAGS];
	unsigned next_tag;
	size_t created;
	const struct oracle_lsrc_case *c;
	char trace[LSRC_TRACE];
	size_t trace_len;
};

/* Fixed tags: a saved source's data, its settings, hotkeys, private settings
 * and filter array; the found and the main canvas; each created source's
 * old private settings. New data from obs_data_create() count from
 * LSRC_NEW. */
#define LSRC_DATA 10
#define LSRC_SETTINGS 20
#define LSRC_HOTKEYS 30
#define LSRC_PRIVATE 40
#define LSRC_ARRAY 50
#define LSRC_CANVAS_FOUND 60
#define LSRC_CANVAS_MAIN 61
#define LSRC_OLD_PRIVATE 70
#define LSRC_NEW 100

#if defined(_MSC_VER)
static __declspec(thread) struct lsrc_fixture *lsrc_current;
static __declspec(thread) struct obs_core *lsrc_obs;
#else
static _Thread_local struct lsrc_fixture *lsrc_current;
static _Thread_local struct obs_core *lsrc_obs;
#endif

static void lsrc_text(const char *text)
{
	struct lsrc_fixture *f = lsrc_current;
	if (!text)
		text = "(null)";
	while (*text && f->trace_len + 1 < sizeof(f->trace))
		f->trace[f->trace_len++] = *text++;
	f->trace[f->trace_len] = '\0';
}

static void lsrc_u64(uint64_t value)
{
	char digits[24];
	size_t n = 0;
	do {
		digits[n++] = (char)('0' + (int)(value % 10));
		value /= 10;
	} while (value);
	char out[24];
	size_t len = 0;
	while (n)
		out[len++] = digits[--n];
	out[len] = '\0';
	lsrc_text(out);
}

static void lsrc_i64(int64_t value)
{
	if (value < 0) {
		lsrc_text("-");
		lsrc_u64((uint64_t)0 - (uint64_t)value);
	} else {
		lsrc_u64((uint64_t)value);
	}
}

static void *lsrc_tag_ptr(unsigned tag)
{
	return &lsrc_current->tags[tag % LSRC_TAGS];
}

/* A tag's number, -1 for NULL, -2 for any other pointer. */
static int lsrc_tag_of(const void *ptr)
{
	if (!ptr)
		return -1;
	const char *p = ptr;
	if (p >= lsrc_current->tags && p < lsrc_current->tags + LSRC_TAGS)
		return (int)(p - lsrc_current->tags);
	return -2;
}

static void lsrc_tag(const void *ptr)
{
	lsrc_i64(lsrc_tag_of(ptr));
}

/* A saved source's index from its data handle, LSRC_POOL for any other. */
static size_t lsrc_saved_of(const obs_data_t *data)
{
	int tag = lsrc_tag_of(data);
	return tag >= LSRC_DATA && tag < LSRC_DATA + LSRC_POOL ? (size_t)(tag - LSRC_DATA) : LSRC_POOL;
}

/* A created source's index, LSRC_SOURCES for any other pointer. */
static size_t lsrc_source_of(const obs_source_t *source)
{
	for (size_t i = 0; i < LSRC_SOURCES; i++) {
		if (source == &lsrc_current->sources[i])
			return i;
	}
	return LSRC_SOURCES;
}

static enum lsrc_key lsrc_key_of(const char *name)
{
	for (size_t k = 0; k < LSRC_K_COUNT; k++) {
		if (name && strcmp(name, lsrc_keys[k]) == 0)
			return (enum lsrc_key)k;
	}
	return LSRC_K_UNKNOWN;
}

static void lsrc_head(const char *what, const obs_data_t *data, const char *name)
{
	lsrc_text(what);
	lsrc_tag(data);
	lsrc_text(",");
	lsrc_text(name);
}

/* The saved source and key a getter reads; false when neither is known. */
static bool lsrc_lookup(const obs_data_t *data, const char *name, const struct oracle_lsrc_saved **saved,
			struct lsrc_store **store, enum lsrc_key *key)
{
	size_t i = lsrc_saved_of(data);
	*key = lsrc_key_of(name);
	if (i == LSRC_POOL || *key == LSRC_K_UNKNOWN)
		return false;
	*saved = &lsrc_current->c->saved[i];
	*store = &lsrc_current->store[i];
	return true;
}

static bool lsrc_present(const struct oracle_lsrc_saved *saved, enum lsrc_key key)
{
	return (saved->present & (1u << key)) != 0;
}

/* Recorders for the original's calls. */

static obs_data_array_t *lsrc_get_array(obs_data_t *data, const char *name)
{
	lsrc_head("ga", data, name);
	lsrc_text(";");
	const struct oracle_lsrc_saved *saved;
	struct lsrc_store *store;
	enum lsrc_key key;
	if (!lsrc_lookup(data, name, &saved, &store, &key) || key != LSRC_K_FILTERS || !lsrc_present(saved, key))
		return NULL;
	return lsrc_tag_ptr(LSRC_ARRAY + (unsigned)lsrc_saved_of(data));
}

static const char *lsrc_get_string(obs_data_t *data, const char *name)
{
	lsrc_head("gs", data, name);
	lsrc_text(";");
	const struct oracle_lsrc_saved *saved;
	struct lsrc_store *store;
	enum lsrc_key key;
	if (!lsrc_lookup(data, name, &saved, &store, &key) || !lsrc_present(saved, key))
		return "";
	size_t i = lsrc_saved_of(data);
	switch (key) {
	case LSRC_K_NAME:
		return lsrc_names[i];
	case LSRC_K_UUID:
		return lsrc_uuids[i];
	case LSRC_K_ID:
		return lsrc_texts[saved->id % LSRC_TEXTS];
	case LSRC_K_VID:
		return lsrc_texts[saved->vid % LSRC_TEXTS];
	case LSRC_K_CANVAS_UUID:
		return lsrc_texts[saved->canvas_uuid % LSRC_TEXTS];
	default:
		return "";
	}
}

static obs_data_t *lsrc_get_obj(obs_data_t *data, const char *name)
{
	lsrc_head("go", data, name);
	lsrc_text(";");
	const struct oracle_lsrc_saved *saved;
	struct lsrc_store *store;
	enum lsrc_key key;
	if (!lsrc_lookup(data, name, &saved, &store, &key) || !lsrc_present(saved, key))
		return NULL;
	unsigned i = (unsigned)lsrc_saved_of(data);
	switch (key) {
	case LSRC_K_SETTINGS:
		return lsrc_tag_ptr(LSRC_SETTINGS + i);
	case LSRC_K_HOTKEYS:
		return lsrc_tag_ptr(LSRC_HOTKEYS + i);
	case LSRC_K_PRIVATE:
		return lsrc_tag_ptr(LSRC_PRIVATE + i);
	default:
		return NULL;
	}
}

static int64_t lsrc_saved_int(const struct oracle_lsrc_saved *saved, enum lsrc_key key)
{
	switch (key) {
	case LSRC_K_PREV_VER:
		return saved->prev_ver;
	case LSRC_K_SYNC:
		return saved->sync;
	case LSRC_K_MIXERS:
		return saved->mixers;
	case LSRC_K_FLAGS:
		return saved->flags;
	case LSRC_K_PTM_DELAY:
		return saved->ptm_delay;
	case LSRC_K_PTT_DELAY:
		return saved->ptt_delay;
	case LSRC_K_DI_MODE:
		return saved->di_mode;
	case LSRC_K_DI_ORDER:
		return saved->di_order;
	case LSRC_K_MON_TYPE:
		return saved->monitoring_type;
	default:
		return 0;
	}
}

static long long lsrc_get_int(obs_data_t *data, const char *name)
{
	lsrc_head("gi", data, name);
	lsrc_text(";");
	const struct oracle_lsrc_saved *saved;
	struct lsrc_store *store;
	enum lsrc_key key;
	if (!lsrc_lookup(data, name, &saved, &store, &key))
		return 0;
	if (lsrc_present(saved, key))
		return lsrc_saved_int(saved, key);
	return store->has_default[key] ? store->def_int[key] : 0;
}

static double lsrc_get_double(obs_data_t *data, const char *name)
{
	lsrc_head("gd", data, name);
	lsrc_text(";");
	const struct oracle_lsrc_saved *saved;
	struct lsrc_store *store;
	enum lsrc_key key;
	if (!lsrc_lookup(data, name, &saved, &store, &key))
		return 0.0;
	if (lsrc_present(saved, key))
		return key == LSRC_K_VOLUME ? saved->volume : key == LSRC_K_BALANCE ? saved->balance : 0.0;
	return store->has_default[key] ? store->def_double[key] : 0.0;
}

static bool lsrc_get_bool(obs_data_t *data, const char *name)
{
	lsrc_head("gb", data, name);
	lsrc_text(";");
	const struct oracle_lsrc_saved *saved;
	struct lsrc_store *store;
	enum lsrc_key key;
	if (!lsrc_lookup(data, name, &saved, &store, &key))
		return false;
	if (store->has_set[key])
		return store->set_bool[key];
	if (lsrc_present(saved, key))
		return (saved->bools & (1u << key)) != 0;
	return store->has_default[key] && store->def_int[key] != 0;
}

static void lsrc_set_default_double(obs_data_t *data, const char *name, double value)
{
	uint64_t bits;
	memcpy(&bits, &value, sizeof(bits));
	lsrc_head("Dd", data, name);
	lsrc_text("=");
	lsrc_u64(bits);
	lsrc_text(";");
	const struct oracle_lsrc_saved *saved;
	struct lsrc_store *store;
	enum lsrc_key key;
	if (lsrc_lookup(data, name, &saved, &store, &key)) {
		store->has_default[key] = true;
		store->def_double[key] = value;
	}
}

static void lsrc_set_default_int(obs_data_t *data, const char *name, long long value)
{
	lsrc_head("Di", data, name);
	lsrc_text("=");
	lsrc_i64(value);
	lsrc_text(";");
	const struct oracle_lsrc_saved *saved;
	struct lsrc_store *store;
	enum lsrc_key key;
	if (lsrc_lookup(data, name, &saved, &store, &key)) {
		store->has_default[key] = true;
		store->def_int[key] = value;
	}
}

static void lsrc_set_default_bool(obs_data_t *data, const char *name, bool value)
{
	lsrc_head("Db", data, name);
	lsrc_text(value ? "=1;" : "=0;");
	const struct oracle_lsrc_saved *saved;
	struct lsrc_store *store;
	enum lsrc_key key;
	if (lsrc_lookup(data, name, &saved, &store, &key)) {
		store->has_default[key] = true;
		store->def_int[key] = value;
	}
}

static void lsrc_set_bool(obs_data_t *data, const char *name, bool value)
{
	lsrc_head("sb", data, name);
	lsrc_text(value ? "=1;" : "=0;");
	const struct oracle_lsrc_saved *saved;
	struct lsrc_store *store;
	enum lsrc_key key;
	if (lsrc_lookup(data, name, &saved, &store, &key)) {
		store->has_set[key] = true;
		store->set_bool[key] = value;
	}
}

static bool lsrc_is_scene(const char *id)
{
	lsrc_text("is");
	lsrc_text(id);
	lsrc_text(";");
	return id && strcmp(id, "scene") == 0;
}

static bool lsrc_is_group(const char *id)
{
	lsrc_text("ig");
	lsrc_text(id);
	lsrc_text(";");
	return id && strcmp(id, "group") == 0;
}

static obs_canvas_t *lsrc_canvas_by_uuid(const char *uuid)
{
	lsrc_text("cu");
	lsrc_text(uuid);
	lsrc_text(";");
	return uuid && strcmp(uuid, "canvas-found") == 0 ? lsrc_tag_ptr(LSRC_CANVAS_FOUND) : NULL;
}

static obs_canvas_t *lsrc_canvas_get_ref(obs_canvas_t *canvas)
{
	lsrc_text("cg");
	lsrc_tag(canvas);
	lsrc_text(";");
	return canvas;
}

static void lsrc_canvas_release(obs_canvas_t *canvas)
{
	lsrc_text("cr");
	lsrc_tag(canvas);
	lsrc_text(";");
}

static obs_source_t *lsrc_create(obs_canvas_t *canvas, const char *id, const char *name, const char *uuid,
				 obs_data_t *settings, obs_data_t *hotkeys, uint32_t prev_ver, bool is_private)
{
	struct lsrc_fixture *f = lsrc_current;
	size_t n = f->created < LSRC_SOURCES ? f->created++ : LSRC_SOURCES - 1;
	lsrc_text("C");
	lsrc_u64(n);
	lsrc_text(",");
	lsrc_tag(canvas);
	lsrc_text(",");
	lsrc_text(id);
	lsrc_text(",");
	lsrc_text(name);
	lsrc_text(",");
	lsrc_text(uuid);
	lsrc_text(",");
	lsrc_tag(settings);
	lsrc_text(",");
	lsrc_tag(hotkeys);
	lsrc_text(",");
	lsrc_u64(prev_ver);
	lsrc_text(is_private ? ",p;" : ",-;");
	struct obs_source *source = &f->sources[n];
	const struct oracle_lsrc_created *answers = &f->c->created[n];
	source->owns_info_id = answers->owns_info_id;
	source->default_flags = answers->default_flags;
	return source;
}

static void lsrc_source_event(const char *what, const obs_source_t *source)
{
	lsrc_text(what);
	lsrc_u64(lsrc_source_of(source));
}

static void lsrc_data_release(obs_data_t *data)
{
	lsrc_text("r");
	lsrc_tag(data);
	lsrc_text(";");
}

static uint32_t lsrc_output_flags(const obs_source_t *source)
{
	lsrc_source_event("of", source);
	lsrc_text(";");
	size_t n = lsrc_source_of(source);
	return n < LSRC_SOURCES ? lsrc_current->c->created[n].caps : 0;
}

static void lsrc_float(const char *what, const obs_source_t *source, float value)
{
	uint32_t bits;
	memcpy(&bits, &value, sizeof(bits));
	lsrc_source_event(what, source);
	lsrc_text("=");
	lsrc_u64(bits);
	lsrc_text(";");
}

static void lsrc_int(const char *what, const obs_source_t *source, int64_t value)
{
	lsrc_source_event(what, source);
	lsrc_text("=");
	lsrc_i64(value);
	lsrc_text(";");
}

static void lsrc_set_volume(obs_source_t *source, float volume)
{
	lsrc_float("V", source, volume);
}

static void lsrc_set_balance(obs_source_t *source, float balance)
{
	lsrc_float("B", source, balance);
}

static void lsrc_set_sync(obs_source_t *source, int64_t offset)
{
	lsrc_int("Y", source, offset);
}

static void lsrc_set_mixers(obs_source_t *source, uint32_t mixers)
{
	lsrc_int("M", source, mixers);
}

static void lsrc_set_flags(obs_source_t *source, uint32_t flags)
{
	lsrc_int("F", source, flags);
}

static void lsrc_set_enabled(obs_source_t *source, bool enabled)
{
	lsrc_int("E", source, enabled);
}

static void lsrc_set_muted(obs_source_t *source, bool muted)
{
	lsrc_int("U", source, muted);
}

static void lsrc_enable_ptm(obs_source_t *source, bool enabled)
{
	lsrc_int("Pm", source, enabled);
}

static void lsrc_set_ptm_delay(obs_source_t *source, uint64_t delay)
{
	lsrc_source_event("Pd", source);
	lsrc_text("=");
	lsrc_u64(delay);
	lsrc_text(";");
}

static void lsrc_enable_ptt(obs_source_t *source, bool enabled)
{
	lsrc_int("Pt", source, enabled);
}

static void lsrc_set_ptt_delay(obs_source_t *source, uint64_t delay)
{
	lsrc_source_event("PT", source);
	lsrc_text("=");
	lsrc_u64(delay);
	lsrc_text(";");
}

static void lsrc_set_di_mode(obs_source_t *source, enum obs_deinterlace_mode mode)
{
	lsrc_int("Im", source, (int64_t)mode);
}

static void lsrc_set_di_order(obs_source_t *source, enum obs_deinterlace_field_order order)
{
	lsrc_int("Io", source, (int64_t)order);
}

static void lsrc_set_monitoring(obs_source_t *source, bool enabled)
{
	lsrc_int("O", source, enabled);
}

static obs_data_t *lsrc_data_create(void)
{
	unsigned tag = lsrc_current->next_tag++;
	obs_data_t *data = lsrc_tag_ptr(LSRC_NEW + tag % (LSRC_TAGS - LSRC_NEW));
	lsrc_text("N");
	lsrc_tag(data);
	lsrc_text(";");
	return data;
}

static size_t lsrc_array_count(obs_data_array_t *array)
{
	lsrc_text("ac");
	lsrc_tag(array);
	lsrc_text(";");
	int tag = lsrc_tag_of(array);
	if (tag < LSRC_ARRAY || tag >= LSRC_ARRAY + LSRC_POOL)
		return 0;
	return lsrc_current->c->saved[tag - LSRC_ARRAY].filter_count;
}

static obs_data_t *lsrc_array_item(obs_data_array_t *array, size_t index)
{
	lsrc_text("ai");
	lsrc_tag(array);
	lsrc_text(",");
	lsrc_u64(index);
	lsrc_text(";");
	int tag = lsrc_tag_of(array);
	if (tag < LSRC_ARRAY || tag >= LSRC_ARRAY + LSRC_POOL)
		return NULL;
	const struct oracle_lsrc_saved *saved = &lsrc_current->c->saved[tag - LSRC_ARRAY];
	if (index >= saved->filter_count)
		return NULL;
	return lsrc_tag_ptr(LSRC_DATA + saved->filters[index]);
}

static void lsrc_filter_add(obs_source_t *source, obs_source_t *filter)
{
	lsrc_source_event("A", source);
	lsrc_text(",");
	lsrc_u64(lsrc_source_of(filter));
	lsrc_text(";");
}

static void lsrc_release(obs_source_t *source)
{
	lsrc_source_event("x", source);
	lsrc_text(";");
}

static void lsrc_array_release(obs_data_array_t *array)
{
	lsrc_text("a");
	lsrc_tag(array);
	lsrc_text(";");
}

/* The C reference's value rules (oracle/source_load.c). */
uint32_t oracle_obs_source_load_prev_ver(int64_t stored);
float oracle_obs_source_load_volume(double volume);
float oracle_obs_source_load_balance(double balance);
uint64_t oracle_obs_source_load_delay(int64_t delay);
int oracle_obs_source_load_deinterlace_mode(int64_t mode);
struct obs_source_load_monitoring oracle_obs_source_load_monitoring_migration(uint32_t prev_ver, uint32_t caps,
									      int64_t monitoring_type);
bool oracle_obs_source_load_monitor_only_mutes(uint32_t prev_ver, uint32_t caps, int64_t monitoring_type);

obs_source_t *oracle_obs_load_source(obs_data_t *source_data);
obs_source_t *oracle_obs_load_private_source(obs_data_t *source_data);

#define obs lsrc_obs
#define obs_data_get_array lsrc_get_array
#define obs_data_get_string lsrc_get_string
#define obs_data_get_obj lsrc_get_obj
#define obs_data_get_int lsrc_get_int
#define obs_data_get_double lsrc_get_double
#define obs_data_get_bool lsrc_get_bool
#define obs_data_set_default_double lsrc_set_default_double
#define obs_data_set_default_int lsrc_set_default_int
#define obs_data_set_default_bool lsrc_set_default_bool
#define obs_data_set_bool lsrc_set_bool
#define obs_source_type_is_scene lsrc_is_scene
#define obs_source_type_is_group lsrc_is_group
#define obs_get_canvas_by_uuid lsrc_canvas_by_uuid
#define obs_canvas_get_ref lsrc_canvas_get_ref
#define obs_canvas_release lsrc_canvas_release
#define obs_source_create_set_last_ver lsrc_create
#define obs_data_release lsrc_data_release
#define obs_source_get_output_flags lsrc_output_flags
#define obs_source_set_volume lsrc_set_volume
#define obs_source_set_balance_value lsrc_set_balance
#define obs_source_set_sync_offset lsrc_set_sync
#define obs_source_set_audio_mixers lsrc_set_mixers
#define obs_source_set_flags lsrc_set_flags
#define obs_source_set_enabled lsrc_set_enabled
#define obs_source_set_muted lsrc_set_muted
#define obs_source_enable_push_to_mute lsrc_enable_ptm
#define obs_source_set_push_to_mute_delay lsrc_set_ptm_delay
#define obs_source_enable_push_to_talk lsrc_enable_ptt
#define obs_source_set_push_to_talk_delay lsrc_set_ptt_delay
#define obs_source_set_deinterlace_mode lsrc_set_di_mode
#define obs_source_set_deinterlace_field_order lsrc_set_di_order
#define obs_source_set_monitoring_enabled lsrc_set_monitoring
#define obs_data_create lsrc_data_create
#define obs_data_array_count lsrc_array_count
#define obs_data_array_item lsrc_array_item
#define obs_source_filter_add lsrc_filter_add
#define obs_source_release lsrc_release
#define obs_data_array_release lsrc_array_release
#define obs_source_load_prev_ver oracle_obs_source_load_prev_ver
#define obs_source_load_volume oracle_obs_source_load_volume
#define obs_source_load_balance oracle_obs_source_load_balance
#define obs_source_load_delay oracle_obs_source_load_delay
#define obs_source_load_deinterlace_mode oracle_obs_source_load_deinterlace_mode
#define obs_source_load_monitoring_migration oracle_obs_source_load_monitoring_migration
#define obs_source_load_monitor_only_mutes oracle_obs_source_load_monitor_only_mutes
#define obs_load_source oracle_obs_load_source
#define obs_load_private_source oracle_obs_load_private_source
#include "libobs/obs-source-load-entry.c.h"
#undef obs_load_private_source
#undef obs_load_source
#undef obs_source_load_monitor_only_mutes
#undef obs_source_load_monitoring_migration
#undef obs_source_load_deinterlace_mode
#undef obs_source_load_delay
#undef obs_source_load_balance
#undef obs_source_load_volume
#undef obs_source_load_prev_ver
#include "source_load_entry_fields.inc"
#undef obs_data_array_release
#undef obs_source_release
#undef obs_source_filter_add
#undef obs_data_array_item
#undef obs_data_array_count
#undef obs_data_create
#undef obs_source_set_monitoring_enabled
#undef obs_source_set_deinterlace_field_order
#undef obs_source_set_deinterlace_mode
#undef obs_source_set_push_to_talk_delay
#undef obs_source_enable_push_to_talk
#undef obs_source_set_push_to_mute_delay
#undef obs_source_enable_push_to_mute
#undef obs_source_set_muted
#undef obs_source_set_enabled
#undef obs_source_set_flags
#undef obs_source_set_audio_mixers
#undef obs_source_set_sync_offset
#undef obs_source_set_balance_value
#undef obs_source_set_volume
#undef obs_source_get_output_flags
#undef obs_data_release
#undef obs_source_create_set_last_ver
#undef obs_canvas_release
#undef obs_canvas_get_ref
#undef obs_get_canvas_by_uuid
#undef obs_source_type_is_group
#undef obs_source_type_is_scene
#undef obs_data_set_bool
#undef obs_data_set_default_bool
#undef obs_data_set_default_int
#undef obs_data_set_default_double
#undef obs_data_get_bool
#undef obs_data_get_double
#undef obs_data_get_int
#undef obs_data_get_obj
#undef obs_data_get_string
#undef obs_data_get_array
#undef obs

/* How many sources a load of saved source `at` creates; 0 for a cycle. */
static size_t lsrc_count(const struct oracle_lsrc_case *c, size_t at, unsigned seen, unsigned depth)
{
	if (depth > LSRC_POOL || (seen & (1u << at)))
		return 0;
	const struct oracle_lsrc_saved *s = &c->saved[at];
	size_t total = 1;
	if (!(s->present & (1u << LSRC_K_FILTERS)))
		return total;
	for (size_t i = 0; i < s->filter_count; i++) {
		size_t sub = lsrc_count(c, s->filters[i], seen | (1u << at), depth + 1);
		if (!sub)
			return 0;
		total += sub;
	}
	return total;
}

static bool lsrc_valid(const struct oracle_lsrc_case *c)
{
	if (c->root >= LSRC_POOL)
		return false;
	for (size_t i = 0; i < LSRC_POOL; i++) {
		const struct oracle_lsrc_saved *s = &c->saved[i];
		if (s->filter_count > LSRC_POOL)
			return false;
		for (size_t j = 0; j < s->filter_count; j++) {
			if (s->filters[j] >= LSRC_POOL)
				return false;
		}
	}
	size_t total = lsrc_count(c, c->root, 0, 0);
	return total && total <= LSRC_SOURCES;
}

static void lsrc_arm(struct lsrc_fixture *f, const struct oracle_lsrc_case *c)
{
	memset(f, 0, sizeof(*f));
	lsrc_current = f;
	lsrc_obs = &f->core;
	f->c = c;
	f->core.data.main_canvas = c->no_main_canvas ? NULL : lsrc_tag_ptr(LSRC_CANVAS_MAIN);
	for (size_t i = 0; i < LSRC_SOURCES; i++) {
		f->sources[i].private_settings = lsrc_tag_ptr(LSRC_OLD_PRIVATE + (unsigned)i);
		f->sources[i].info.unversioned_id = bstrdup("orig");
	}
}

static void lsrc_disarm(struct lsrc_fixture *f)
{
	for (size_t i = 0; i < LSRC_SOURCES; i++) {
		bfree((void *)(uintptr_t)f->sources[i].info.unversioned_id);
		f->sources[i].info.unversioned_id = NULL;
	}
	lsrc_current = NULL;
	lsrc_obs = NULL;
}

static void lsrc_run(lsrc_load_fn public_load, lsrc_load_fn private_load, const struct oracle_lsrc_case *c,
		     struct lsrc_fixture *f)
{
	lsrc_arm(f, c);
	obs_source_t *source = (c->is_private ? private_load : public_load)(lsrc_tag_ptr(LSRC_DATA + c->root));
	lsrc_text("=");
	lsrc_u64(lsrc_source_of(source));
	/* The fields the load wrote. */
	for (size_t i = 0; i < f->created; i++) {
		lsrc_text("|");
		lsrc_u64(i);
		lsrc_text(":");
		lsrc_text(f->sources[i].info.unversioned_id);
		lsrc_text(",");
		lsrc_tag(f->sources[i].private_settings);
	}
	lsrc_disarm(f);
}

/* 0: match. 1: the traces differ. 0x100: the case does not fit the fixture,
 * 0x200: out of memory. */
unsigned oracle_source_load_entry_probe(lsrc_load_fn public_load, lsrc_load_fn private_load,
					const struct oracle_lsrc_case *c);
unsigned oracle_source_load_entry_probe(lsrc_load_fn public_load, lsrc_load_fn private_load,
					const struct oracle_lsrc_case *c)
{
	if (!lsrc_valid(c))
		return 0x100;
	struct lsrc_fixture *original = malloc(sizeof(*original));
	struct lsrc_fixture *f = malloc(sizeof(*f));
	if (!f || !original) {
		free(original);
		free(f);
		return 0x200;
	}
	lsrc_run(oracle_obs_load_source, oracle_obs_load_private_source, c, original);
	lsrc_run(public_load, private_load, c, f);
	unsigned diff = strcmp(original->trace, f->trace) != 0 ? 1 : 0;
	free(original);
	free(f);
	return diff;
}

static void lsrc_copy(char *out, size_t size, const char *text)
{
	if (!size)
		return;
	size_t n = strlen(text);
	if (n >= size)
		n = size - 1;
	memcpy(out, text, n);
	out[n] = '\0';
}

/* A run's trace: the candidate's, or the original's when both are NULL;
 * false when the case does not fit. */
bool oracle_source_load_entry_trace(lsrc_load_fn public_load, lsrc_load_fn private_load,
				    const struct oracle_lsrc_case *c, char *trace, size_t trace_size);
bool oracle_source_load_entry_trace(lsrc_load_fn public_load, lsrc_load_fn private_load,
				    const struct oracle_lsrc_case *c, char *trace, size_t trace_size)
{
	if (!lsrc_valid(c))
		return false;
	struct lsrc_fixture *f = malloc(sizeof(*f));
	if (!f)
		return false;
	if (!public_load || !private_load)
		lsrc_run(oracle_obs_load_source, oracle_obs_load_private_source, c, f);
	else
		lsrc_run(public_load, private_load, c, f);
	lsrc_copy(trace, trace_size, f->trace);
	free(f);
	return true;
}

/* The adapters against the real fields, one step each. */
bool oracle_source_load_entry_adapters(void);
bool oracle_source_load_entry_adapters(void)
{
	struct oracle_lsrc_case c;
	memset(&c, 0, sizeof(c));
	struct lsrc_fixture *f = malloc(sizeof(*f));
	if (!f)
		return false;
	lsrc_arm(f, &c);
	obs_source_t *s = &f->sources[0];
	s->owns_info_id = true;
	s->default_flags = 0x24;
	bool ok = true;

	ok = ok && obs_source_load_entry_owns_info_id(s) && !obs_source_load_entry_owns_info_id(&f->sources[1]);
	ok = ok && obs_source_load_entry_default_flags(s) == 0x24;
	ok = ok && obs_source_load_entry_private_settings(s) == lsrc_tag_ptr(LSRC_OLD_PRIVATE);
	obs_source_load_entry_set_private_settings(s, lsrc_tag_ptr(7));
	ok = ok && s->private_settings == lsrc_tag_ptr(7);
	obs_source_load_entry_set_unversioned_id(s, "fresh");
	ok = ok && strcmp(s->info.unversioned_id, "fresh") == 0;
	ok = ok && obs_source_load_entry_main_canvas_ref() == lsrc_tag_ptr(LSRC_CANVAS_MAIN);
	ok = ok && strcmp(f->trace, "cg61;") == 0;

	lsrc_disarm(f);
	free(f);
	return ok;
}
