/* Original obs_save_source() (#6549) and the real-header adapters of
 * obs-source-save-fields.c.h on one recording fixture. Under cargo test
 * these adapters are the only definitions of their real names, so the Rust
 * shim reaches this fixture.
 *
 * The fixture holds a pool of real struct obs_source entries, each with the
 * case's hotkey data, private settings, unversioned and versioned ids, type
 * and filter list (real fields), and the case's getter answers. Every getter,
 * every obs_data / obs_data_array call, the source's own save callback, the
 * hotkey save, the canvas calls, the transition save, the filter mutex and
 * obs_source_get_ref / obs_source_release go to recorders that append one
 * token each to a text trace, with their source, their data and array tags
 * and, for the setters, the key and the exact value (doubles as their bits).
 * A source with no reference left answers obs_source_get_ref with NULL. On a
 * source whose case asks for it, the save callback edits the source's own
 * fields (hotkey data, private settings, both ids and the transition type),
 * so a field read made after the callback instead of before it, or before
 * instead of after, shows in the trace.
 *
 * The probe runs the original and a candidate on the same case and reports,
 * instead of aborting, any difference in the traces or a filter mutex left
 * held, so mutants are observable.
 *
 * Excluded: a NULL or dead source and another thread's edit of the filter
 * list, outside the original's contract; the real data, hotkeys, canvases
 * and transitions stay unchanged Tier 2 (test_save_sources,
 * test_source_filter_backup, test_source_transition_restore, ...). */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

#define SVS_POOL 6
#define SVS_TRACE 32768
#define SVS_TAGS 256

/* Case bits per source. */
#define SVS_ENABLED 0x001
#define SVS_MUTED 0x002
#define SVS_PTM 0x004
#define SVS_PTT 0x008
#define SVS_MONITORING 0x010
#define SVS_TRANSITION 0x020
#define SVS_DYING 0x040
#define SVS_CANVAS 0x080
#define SVS_HOTKEYS 0x100
#define SVS_EDIT 0x200
#define SVS_NULL_HOTKEY_DATA 0x400

struct oracle_svs_source {
	float volume;
	float balance;
	uint32_t mixers;
	uint32_t flags;
	int64_t sync;
	uint64_t ptm_delay;
	uint64_t ptt_delay;
	int32_t di_mode;
	int32_t di_order;
	uint32_t bits;
	uint8_t filter_count;
	uint8_t filters[SVS_POOL];
};

struct oracle_svs_case {
	struct oracle_svs_source sources[SVS_POOL];
	uint8_t root;
};

typedef obs_data_t *(*svs_save_fn)(obs_source_t *source);

struct svs_fixture {
	struct obs_source sources[SVS_POOL];
	obs_source_t *lists[SVS_POOL][SVS_POOL];
	char tags[SVS_TAGS];
	unsigned next_tag;
	unsigned depth[SVS_POOL];
	const struct oracle_svs_case *c;
	char trace[SVS_TRACE];
	size_t trace_len;
};

/* Fixed tags: a source's settings, its first hotkey data, its private
 * settings, its edited hotkey data and private settings, and its canvas. */
#define SVS_SETTINGS 200
#define SVS_HOTKEY 206
#define SVS_PRIVATE 212
#define SVS_HOTKEY_EDIT 218
#define SVS_PRIVATE_EDIT 224
#define SVS_CANVAS_TAG 230

#if defined(_MSC_VER)
static __declspec(thread) struct svs_fixture *svs_current;
#else
static _Thread_local struct svs_fixture *svs_current;
#endif

static const char *const svs_names[SVS_POOL] = {"src-a", "src-b", "src-c", "src-d", "src-e", "src-f"};
static const char *const svs_uuids[SVS_POOL] = {"uuid-a", "uuid-b", NULL, "uuid-d", "uuid-e", "uuid-f"};

static void svs_text(const char *text)
{
	struct svs_fixture *f = svs_current;
	if (!text)
		text = "(null)";
	while (*text && f->trace_len + 1 < sizeof(f->trace))
		f->trace[f->trace_len++] = *text++;
	f->trace[f->trace_len] = '\0';
}

static void svs_u64(uint64_t value)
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
	svs_text(out);
}

static void svs_i64(int64_t value)
{
	if (value < 0) {
		svs_text("-");
		svs_u64((uint64_t)0 - (uint64_t)value);
	} else {
		svs_u64((uint64_t)value);
	}
}

static void *svs_tag_ptr(unsigned tag)
{
	return &svs_current->tags[tag % SVS_TAGS];
}

/* A tag's number, -1 for NULL, -2 for any other pointer. */
static int svs_tag_of(const void *ptr)
{
	if (!ptr)
		return -1;
	const char *p = ptr;
	if (p >= svs_current->tags && p < svs_current->tags + SVS_TAGS)
		return (int)(p - svs_current->tags);
	return -2;
}

static void svs_tag(const void *ptr)
{
	svs_i64(svs_tag_of(ptr));
}

static void *svs_new_tag(void)
{
	unsigned tag = svs_current->next_tag++;
	return svs_tag_ptr(tag < SVS_SETTINGS ? tag : SVS_SETTINGS - 1);
}

/* A pool source's index, SVS_POOL for any other pointer. */
static size_t svs_index(const obs_source_t *source)
{
	for (size_t i = 0; i < SVS_POOL; i++) {
		if (source == &svs_current->sources[i])
			return i;
	}
	return SVS_POOL;
}

static const struct oracle_svs_source *svs_case_of(const obs_source_t *source)
{
	size_t i = svs_index(source);
	return i < SVS_POOL ? &svs_current->c->sources[i] : NULL;
}

static void svs_event(const char *what, const obs_source_t *source)
{
	svs_text(what);
	size_t i = svs_index(source);
	svs_u64(i);
	svs_text(";");
}

/* Recorders for the original's calls. */

static obs_data_array_t *svs_array_create(void)
{
	obs_data_array_t *array = svs_new_tag();
	svs_text("A");
	svs_tag(array);
	svs_text(";");
	return array;
}

static obs_data_t *svs_data_create(void)
{
	obs_data_t *data = svs_new_tag();
	svs_text("D");
	svs_tag(data);
	svs_text(";");
	return data;
}

static obs_data_t *svs_get_settings(const obs_source_t *source)
{
	svs_event("gs", source);
	return svs_tag_ptr(SVS_SETTINGS + (unsigned)svs_index(source));
}

static float svs_get_volume(const obs_source_t *source)
{
	svs_event("gv", source);
	return svs_case_of(source) ? svs_case_of(source)->volume : 0.0f;
}

static float svs_get_balance(const obs_source_t *source)
{
	svs_event("gb", source);
	return svs_case_of(source) ? svs_case_of(source)->balance : 0.0f;
}

static uint32_t svs_get_mixers(const obs_source_t *source)
{
	svs_event("gm", source);
	return svs_case_of(source) ? svs_case_of(source)->mixers : 0;
}

static int64_t svs_get_sync(const obs_source_t *source)
{
	svs_event("gy", source);
	return svs_case_of(source) ? svs_case_of(source)->sync : 0;
}

static uint32_t svs_get_flags(const obs_source_t *source)
{
	svs_event("gf", source);
	return svs_case_of(source) ? svs_case_of(source)->flags : 0;
}

static const char *svs_get_name(const obs_source_t *source)
{
	svs_event("gn", source);
	size_t i = svs_index(source);
	return i < SVS_POOL ? svs_names[i] : NULL;
}

static const char *svs_get_uuid(const obs_source_t *source)
{
	svs_event("gu", source);
	size_t i = svs_index(source);
	return i < SVS_POOL ? svs_uuids[i] : NULL;
}

static bool svs_bit(const obs_source_t *source, uint32_t bit)
{
	return svs_case_of(source) && (svs_case_of(source)->bits & bit) != 0;
}

static bool svs_enabled(const obs_source_t *source)
{
	svs_event("ge", source);
	return svs_bit(source, SVS_ENABLED);
}

static bool svs_muted(const obs_source_t *source)
{
	svs_event("gM", source);
	return svs_bit(source, SVS_MUTED);
}

static bool svs_ptm(obs_source_t *source)
{
	svs_event("gp", source);
	return svs_bit(source, SVS_PTM);
}

static uint64_t svs_ptm_delay(obs_source_t *source)
{
	svs_event("gP", source);
	return svs_case_of(source) ? svs_case_of(source)->ptm_delay : 0;
}

static bool svs_ptt(obs_source_t *source)
{
	svs_event("gt", source);
	return svs_bit(source, SVS_PTT);
}

static uint64_t svs_ptt_delay(obs_source_t *source)
{
	svs_event("gT", source);
	return svs_case_of(source) ? svs_case_of(source)->ptt_delay : 0;
}

static bool svs_monitoring(const obs_source_t *source)
{
	svs_event("go", source);
	return svs_bit(source, SVS_MONITORING);
}

static enum obs_deinterlace_mode svs_di_mode(const obs_source_t *source)
{
	svs_event("gd", source);
	return (enum obs_deinterlace_mode)(svs_case_of(source) ? svs_case_of(source)->di_mode : 0);
}

static enum obs_deinterlace_field_order svs_di_order(const obs_source_t *source)
{
	svs_event("gD", source);
	return (enum obs_deinterlace_field_order)(svs_case_of(source) ? svs_case_of(source)->di_order : 0);
}

static obs_canvas_t *svs_get_canvas(const obs_source_t *source)
{
	svs_event("gc", source);
	if (!svs_bit(source, SVS_CANVAS))
		return NULL;
	return svs_tag_ptr(SVS_CANVAS_TAG + (unsigned)svs_index(source));
}

static const char *svs_canvas_uuid(const obs_canvas_t *canvas)
{
	svs_text("cu");
	svs_tag(canvas);
	svs_text(";");
	return svs_tag_of(canvas) == SVS_CANVAS_TAG + 1 ? NULL : "canvas-uuid";
}

static void svs_canvas_release(obs_canvas_t *canvas)
{
	svs_text("cr");
	svs_tag(canvas);
	svs_text(";");
}

/* The source's own save callback; on an SVS_EDIT source it edits the
 * source's fields the save reads directly. */
static void svs_source_save(obs_source_t *source)
{
	svs_event("S", source);
	size_t i = svs_index(source);
	if (i < SVS_POOL && svs_bit(source, SVS_EDIT)) {
		source->context.hotkey_data = svs_tag_ptr(SVS_HOTKEY_EDIT + (unsigned)i);
		source->private_settings = svs_tag_ptr(SVS_PRIVATE_EDIT + (unsigned)i);
		source->info.unversioned_id = "edited";
		source->info.id = "edited_v2";
		source->info.type = source->info.type == OBS_SOURCE_TYPE_TRANSITION ? OBS_SOURCE_TYPE_INPUT
										    : OBS_SOURCE_TYPE_TRANSITION;
	}
}

static obs_data_t *svs_hotkeys_save(obs_source_t *source)
{
	svs_event("H", source);
	return svs_bit(source, SVS_HOTKEYS) ? svs_new_tag() : NULL;
}

static void svs_data_release(obs_data_t *data)
{
	svs_text("r");
	svs_tag(data);
	svs_text(";");
}

static void svs_set_head(const char *what, const obs_data_t *data, const char *name)
{
	svs_text(what);
	svs_tag(data);
	svs_text(",");
	svs_text(name);
	svs_text("=");
}

static void svs_set_int(obs_data_t *data, const char *name, long long value)
{
	svs_set_head("si", data, name);
	svs_i64(value);
	svs_text(";");
}

static void svs_set_string(obs_data_t *data, const char *name, const char *value)
{
	svs_set_head("ss", data, name);
	svs_text(value);
	svs_text(";");
}

static void svs_set_obj(obs_data_t *data, const char *name, obs_data_t *obj)
{
	svs_set_head("so", data, name);
	svs_tag(obj);
	svs_text(";");
}

static void svs_set_double(obs_data_t *data, const char *name, double value)
{
	uint64_t bits;
	memcpy(&bits, &value, sizeof(bits));
	svs_set_head("sd", data, name);
	svs_u64(bits);
	svs_text(";");
}

static void svs_set_bool(obs_data_t *data, const char *name, bool value)
{
	svs_set_head("sb", data, name);
	svs_text(value ? "1;" : "0;");
}

static void svs_set_array(obs_data_t *data, const char *name, obs_data_array_t *array)
{
	svs_set_head("sa", data, name);
	svs_tag(array);
	svs_text(";");
}

static void svs_transition_save(obs_source_t *source, obs_data_t *data)
{
	svs_event("T", source);
	svs_tag(data);
	svs_text(";");
}

/* The filter mutex of a pool source: 'L' and 'U' with the source, 'R' for
 * any other mutex or an unlock without a hold. */
static size_t svs_mutex_index(const pthread_mutex_t *mutex)
{
	for (size_t i = 0; i < SVS_POOL; i++) {
		if (mutex == &svs_current->sources[i].filter_mutex)
			return i;
	}
	return SVS_POOL;
}

static int svs_lock(pthread_mutex_t *mutex)
{
	size_t i = svs_mutex_index(mutex);
	if (i == SVS_POOL) {
		svs_text("R;");
		return 0;
	}
	svs_event("L", &svs_current->sources[i]);
	svs_current->depth[i]++;
	return 0;
}

static int svs_unlock(pthread_mutex_t *mutex)
{
	size_t i = svs_mutex_index(mutex);
	if (i == SVS_POOL || !svs_current->depth[i]) {
		svs_text("R;");
		return 0;
	}
	svs_event("U", &svs_current->sources[i]);
	svs_current->depth[i]--;
	return 0;
}

/* The hotkey mutex (#8421): 'K' on lock and 'k' on unlock, each with every
 * pool source's hotkey data at that moment, so the trace shows the swap
 * inside the hold. */
static void svs_hotkey_data_tags(void)
{
	for (size_t i = 0; i < SVS_POOL; i++) {
		svs_text(i ? "," : "");
		svs_tag(svs_current->sources[i].context.hotkey_data);
	}
	svs_text(";");
}

static void svs_hotkeys_lock(void)
{
	svs_text("K");
	svs_hotkey_data_tags();
}

static void svs_hotkeys_unlock(void)
{
	svs_text("k");
	svs_hotkey_data_tags();
}

/* 'G' and the filter; 'X' when no filter mutex is held. */
static obs_source_t *svs_get_ref(obs_source_t *source)
{
	bool held = false;
	for (size_t i = 0; i < SVS_POOL; i++)
		held = held || svs_current->depth[i];
	if (!held)
		svs_text("X");
	svs_event("G", source);
	return svs_bit(source, SVS_DYING) ? NULL : source;
}

static void svs_release(obs_source_t *source)
{
	svs_event("x", source);
}

static size_t svs_array_push(obs_data_array_t *array, obs_data_t *data)
{
	svs_text("P");
	svs_tag(array);
	svs_text(",");
	svs_tag(data);
	svs_text(";");
	return 0;
}

static void svs_array_release(obs_data_array_t *array)
{
	svs_text("a");
	svs_tag(array);
	svs_text(";");
}

obs_data_t *oracle_obs_save_source(obs_source_t *source);

/* The mingw build renames every pthread function on the command line
 * (w32-pthreads): keep that name for the rest of the file and use the
 * recorders only for the original and the adapters. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock svs_lock
#define pthread_mutex_unlock svs_unlock
#define obs_data_array_create svs_array_create
#define obs_data_create svs_data_create
#define obs_source_get_settings svs_get_settings
#define obs_source_get_volume svs_get_volume
#define obs_source_get_balance_value svs_get_balance
#define obs_source_get_audio_mixers svs_get_mixers
#define obs_source_get_sync_offset svs_get_sync
#define obs_source_get_flags svs_get_flags
#define obs_source_get_name svs_get_name
#define obs_source_get_uuid svs_get_uuid
#define obs_source_enabled svs_enabled
#define obs_source_muted svs_muted
#define obs_source_push_to_mute_enabled svs_ptm
#define obs_source_get_push_to_mute_delay svs_ptm_delay
#define obs_source_push_to_talk_enabled svs_ptt
#define obs_source_get_push_to_talk_delay svs_ptt_delay
#define obs_source_get_monitoring_enabled svs_monitoring
#define obs_source_get_deinterlace_mode svs_di_mode
#define obs_source_get_deinterlace_field_order svs_di_order
#define obs_source_get_canvas svs_get_canvas
#define obs_source_save svs_source_save
#define obs_hotkeys_save_source svs_hotkeys_save
#define obs_hotkeys_mutex_lock svs_hotkeys_lock
#define obs_hotkeys_mutex_unlock svs_hotkeys_unlock
#define obs_data_release svs_data_release
#define obs_data_set_int svs_set_int
#define obs_data_set_string svs_set_string
#define obs_data_set_obj svs_set_obj
#define obs_data_set_double svs_set_double
#define obs_data_set_bool svs_set_bool
#define obs_data_set_array svs_set_array
#define obs_canvas_get_uuid svs_canvas_uuid
#define obs_canvas_release svs_canvas_release
#define obs_transition_save svs_transition_save
#define obs_source_get_ref svs_get_ref
#define obs_source_release svs_release
#define obs_data_array_push_back svs_array_push
#define obs_data_array_release svs_array_release
#define obs_save_source oracle_obs_save_source
#include "libobs/obs-source-save-entry.c.h"
#undef obs_save_source
#include "source_save_fields.inc"
#undef obs_data_array_release
#undef obs_data_array_push_back
#undef obs_source_release
#undef obs_source_get_ref
#undef obs_transition_save
#undef obs_canvas_release
#undef obs_canvas_get_uuid
#undef obs_data_set_array
#undef obs_data_set_bool
#undef obs_data_set_double
#undef obs_data_set_obj
#undef obs_data_set_string
#undef obs_data_set_int
#undef obs_data_release
#undef obs_hotkeys_mutex_unlock
#undef obs_hotkeys_mutex_lock
#undef obs_hotkeys_save_source
#undef obs_source_save
#undef obs_source_get_canvas
#undef obs_source_get_deinterlace_field_order
#undef obs_source_get_deinterlace_mode
#undef obs_source_get_monitoring_enabled
#undef obs_source_get_push_to_talk_delay
#undef obs_source_push_to_talk_enabled
#undef obs_source_get_push_to_mute_delay
#undef obs_source_push_to_mute_enabled
#undef obs_source_muted
#undef obs_source_enabled
#undef obs_source_get_uuid
#undef obs_source_get_name
#undef obs_source_get_flags
#undef obs_source_get_sync_offset
#undef obs_source_get_audio_mixers
#undef obs_source_get_balance_value
#undef obs_source_get_volume
#undef obs_source_get_settings
#undef obs_data_create
#undef obs_data_array_create
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

/* A case fits when its root and every filter are pool indices and no source
 * is (transitively) its own filter. */
static bool svs_acyclic(const struct oracle_svs_case *c, size_t at, unsigned seen, unsigned depth)
{
	if (depth > SVS_POOL || (seen & (1u << at)))
		return false;
	const struct oracle_svs_source *s = &c->sources[at];
	for (size_t i = 0; i < s->filter_count; i++) {
		if (!svs_acyclic(c, s->filters[i], seen | (1u << at), depth + 1))
			return false;
	}
	return true;
}

static bool svs_valid(const struct oracle_svs_case *c)
{
	if (c->root >= SVS_POOL)
		return false;
	for (size_t i = 0; i < SVS_POOL; i++) {
		const struct oracle_svs_source *s = &c->sources[i];
		if (s->filter_count > SVS_POOL)
			return false;
		for (size_t j = 0; j < s->filter_count; j++) {
			if (s->filters[j] >= SVS_POOL)
				return false;
		}
	}
	return svs_acyclic(c, c->root, 0, 0);
}

static void svs_arm(struct svs_fixture *f, const struct oracle_svs_case *c)
{
	memset(f, 0, sizeof(*f));
	svs_current = f;
	f->c = c;
	f->next_tag = 1;
	for (size_t i = 0; i < SVS_POOL; i++) {
		struct obs_source *source = &f->sources[i];
		const struct oracle_svs_source *s = &c->sources[i];
		source->context.hotkey_data = (s->bits & SVS_NULL_HOTKEY_DATA) ? NULL
									       : svs_tag_ptr(SVS_HOTKEY + (unsigned)i);
		source->private_settings = svs_tag_ptr(SVS_PRIVATE + (unsigned)i);
		source->info.unversioned_id = (i == 4) ? NULL : "kind";
		source->info.id = "kind_v2";
		source->info.type = (s->bits & SVS_TRANSITION) ? OBS_SOURCE_TYPE_TRANSITION
							       : (i ? OBS_SOURCE_TYPE_FILTER : OBS_SOURCE_TYPE_INPUT);
		for (size_t j = 0; j < s->filter_count; j++)
			f->lists[i][j] = &f->sources[s->filters[j]];
		source->filters.array = f->lists[i];
		source->filters.num = s->filter_count;
		source->filters.capacity = SVS_POOL;
	}
}

static void svs_run(svs_save_fn save, const struct oracle_svs_case *c, struct svs_fixture *f)
{
	svs_arm(f, c);
	obs_data_t *data = save(&f->sources[c->root]);
	svs_text("=");
	svs_tag(data);
	/* The fields the save wrote. */
	svs_text("|h");
	svs_tag(f->sources[c->root].context.hotkey_data);
	svs_current = NULL;
}

static bool svs_unlocked(const struct svs_fixture *f)
{
	for (size_t i = 0; i < SVS_POOL; i++) {
		if (f->depth[i])
			return false;
	}
	return true;
}

/* 0: match. 1: the traces differ, 4: the candidate (or the original) left a
 * filter mutex held. 0x100: the case does not fit the fixture, 0x200: out of
 * memory. */
unsigned oracle_source_save_probe(svs_save_fn candidate, const struct oracle_svs_case *c);
unsigned oracle_source_save_probe(svs_save_fn candidate, const struct oracle_svs_case *c)
{
	if (!svs_valid(c))
		return 0x100;
	struct svs_fixture *original = malloc(sizeof(*original));
	struct svs_fixture *f = malloc(sizeof(*f));
	if (!f || !original) {
		free(original);
		free(f);
		return 0x200;
	}
	svs_run(oracle_obs_save_source, c, original);
	svs_run(candidate, c, f);
	unsigned diff = 0;
	if (strcmp(original->trace, f->trace) != 0)
		diff |= 1;
	if (!svs_unlocked(original) || !svs_unlocked(f))
		diff |= 4;
	free(original);
	free(f);
	return diff;
}

static void svs_copy(char *out, size_t size, const char *text)
{
	if (!size)
		return;
	size_t n = strlen(text);
	if (n >= size)
		n = size - 1;
	memcpy(out, text, n);
	out[n] = '\0';
}

/* A run's trace: the candidate's, or the original's when `candidate` is
 * NULL; false when it left a mutex held or the case does not fit. */
bool oracle_source_save_trace(svs_save_fn candidate, const struct oracle_svs_case *c, char *trace, size_t trace_size);
bool oracle_source_save_trace(svs_save_fn candidate, const struct oracle_svs_case *c, char *trace, size_t trace_size)
{
	if (!svs_valid(c))
		return false;
	struct svs_fixture *f = malloc(sizeof(*f));
	if (!f)
		return false;
	svs_run(candidate ? candidate : oracle_obs_save_source, c, f);
	svs_copy(trace, trace_size, f->trace);
	bool released = svs_unlocked(f);
	free(f);
	return released;
}

/* The adapters against the real fields, one step each. */
bool oracle_source_save_adapters(void);
bool oracle_source_save_adapters(void)
{
	struct oracle_svs_case c;
	memset(&c, 0, sizeof(c));
	c.sources[0].bits = SVS_TRANSITION;
	c.sources[0].filter_count = 2;
	c.sources[0].filters[0] = 2;
	c.sources[0].filters[1] = 1;
	struct svs_fixture *f = malloc(sizeof(*f));
	if (!f)
		return false;
	svs_arm(f, &c);
	obs_source_t *s = &f->sources[0];
	bool ok = true;

	ok = ok && obs_source_save_hotkey_data(s) == svs_tag_ptr(SVS_HOTKEY);
	ok = ok && obs_source_save_private_settings(s) == svs_tag_ptr(SVS_PRIVATE);
	ok = ok && strcmp(obs_source_save_unversioned_id(s), "kind") == 0;
	ok = ok && strcmp(obs_source_save_versioned_id(s), "kind_v2") == 0;
	ok = ok && obs_source_save_is_transition(s) && !obs_source_save_is_transition(&f->sources[1]);
	ok = ok && obs_source_save_swap_hotkey_data(s, svs_tag_ptr(7)) == svs_tag_ptr(SVS_HOTKEY);
	ok = ok && s->context.hotkey_data == svs_tag_ptr(7);
	obs_source_save_filter_lock(s);
	ok = ok && f->depth[0] == 1;
	ok = ok && obs_source_save_filter_count(s) == 2;
	ok = ok && obs_source_save_filter_at(s, 0) == &f->sources[2] &&
	     obs_source_save_filter_at(s, 1) == &f->sources[1];
	obs_source_save_filter_unlock(s);
	ok = ok && f->depth[0] == 0;
	ok = ok && strcmp(f->trace, "K206,207,208,209,210,211;k7,207,208,209,210,211;L0;U0;") == 0;

	svs_current = NULL;
	free(f);
	return ok;
}
