/* Tier 3 for obs_canvas_insert_source() and obs_canvas_remove_source()
 * (#6604): the original (obs-canvas-source-list.c.h, renamed oracle_*) and the
 * production adapters of obs-canvas-source-list-fields.c.h over real struct
 * obs_source, struct obs_canvas, struct obs_scene and struct obs_scene_item
 * layouts. The references, the weak canvases, the signal, the scene predicates
 * and both enumerations are recording stand-ins, shared by both sides, so every
 * call is traced in order. The name table is one for the original only: the Rust
 * uses the canvas's real list (#7702). The stand-in keeps the same `listed_in`,
 * so a signal can record for both whether the source is in the list. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "obs-internal.h"
#include "obs-scene.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { CSL_SOURCES = 6, CSL_SCENES = 3, CSL_ITEMS = 4, CSL_NONE = 255 };

#define CSL_FLIP_ON_SIGNAL 1u

struct csl_fixture {
	struct obs_source sources[CSL_SOURCES];
	struct obs_canvas canvases[2];
	struct obs_weak_canvas weak[2];
	struct obs_scene scenes[CSL_SCENES];
	struct obs_scene_item items[CSL_SCENES][CSL_ITEMS];
	struct obs_core core;
	pthread_mutex_t other_mutex;
	bool alive[2];
	unsigned scene_mask;
	unsigned group_mask;
	unsigned mutate;
	/* The original's lists. */
	obs_source_t *listed[2][CSL_SOURCES];
	size_t count[2];
	char trace[8192];
	size_t trace_len;
};

static _Thread_local struct obs_core *csl_obs;
static _Thread_local struct csl_fixture *csl_current;

static bool csl_is_scene(const obs_source_t *source);
static obs_source_t *csl_get_ref(obs_source_t *source);
static obs_weak_canvas_t *csl_get_weak(obs_canvas_t *canvas);
static void csl_insert_name(struct obs_context_data *context, pthread_mutex_t *mutex, void *pfirst);
static void csl_signal(const char *signal, obs_canvas_t *canvas, obs_source_t *source);
static obs_canvas_t *csl_get_canvas(obs_weak_canvas_t *weak);
static void csl_release_weak(obs_weak_canvas_t *weak);
static obs_weak_canvas_t *csl_own_weak(const obs_source_t *source);
static void csl_remove_name(struct obs_context_data *context, pthread_mutex_t *mutex, void *phead);
static void csl_release_source(obs_source_t *source);
static bool csl_is_group(const obs_source_t *source);
static void csl_enum_scenes(obs_canvas_t *canvas, bool (*callback)(void *, obs_source_t *), void *param);
static obs_scene_t *csl_scene_from_source(const obs_source_t *source);
static void csl_enum_items(obs_scene_t *scene, bool (*callback)(obs_scene_t *, obs_sceneitem_t *, void *), void *param);
static void csl_item_remove(obs_sceneitem_t *item);
static void csl_release_canvas(obs_canvas_t *canvas);
static obs_canvas_t *csl_hold_canvas(obs_canvas_t *canvas);

void oracle_obs_canvas_insert_source(obs_canvas_t *canvas, obs_source_t *source);
void oracle_obs_canvas_remove_source(obs_source_t *source);
#define obs_canvas_rules_holds_scenes oracle_obs_canvas_rules_holds_scenes
#include "obs-canvas-rules.h"
#define obs csl_obs
#define obs_source_is_scene csl_is_scene
#define obs_source_get_ref csl_get_ref
#define obs_canvas_get_weak_canvas csl_get_weak
#define obs_context_data_insert_name csl_insert_name
#define canvas_dosignal_source csl_signal
#define obs_weak_canvas_get_canvas csl_get_canvas
#define obs_weak_canvas_release csl_release_weak
#define obs_context_data_remove_name csl_remove_name
#define obs_source_release csl_release_source
#define obs_source_is_group csl_is_group
#define obs_canvas_enum_scenes csl_enum_scenes
#define obs_scene_from_source csl_scene_from_source
#define obs_scene_enum_items csl_enum_items
#define obs_sceneitem_remove csl_item_remove
#define obs_canvas_release csl_release_canvas
#define obs_canvas_insert_source oracle_obs_canvas_insert_source
#define obs_canvas_remove_source oracle_obs_canvas_remove_source
#include "canvas-source-list.inc"
#undef obs_canvas_remove_source
#undef obs_canvas_insert_source
/* The Rust takes a weak reference of its own for the call (#7743), and holds the
 * canvas for an insert (#7702). */
#define obs_source_canvas_getter_weak csl_own_weak
#define obs_canvas_get_ref csl_hold_canvas
#include "canvas_source_list_fields.inc"
#undef obs_canvas_get_ref
#undef obs_source_canvas_getter_weak
#undef obs_canvas_release
#undef obs_sceneitem_remove
#undef obs_scene_enum_items
#undef obs_scene_from_source
#undef obs_canvas_enum_scenes
#undef obs_source_is_group
#undef obs_source_release
#undef obs_context_data_remove_name
#undef obs_weak_canvas_release
#undef obs_weak_canvas_get_canvas
#undef canvas_dosignal_source
#undef obs_context_data_insert_name
#undef obs_canvas_get_weak_canvas
#undef obs_source_get_ref
#undef obs_source_is_scene
#undef obs
#undef obs_canvas_rules_holds_scenes

#ifdef __GNUC__
__attribute__((format(printf, 1, 2)))
#endif
static void csl_log(const char *format, ...)
{
	struct csl_fixture *f = csl_current;
	va_list args;
	va_start(args, format);
	int n = vsnprintf(f->trace + f->trace_len, sizeof(f->trace) - f->trace_len, format, args);
	va_end(args);
	if (n < 0 || (size_t)n >= sizeof(f->trace) - f->trace_len)
		abort();
	f->trace_len += (size_t)n;
}

static int csl_source_index(const obs_source_t *source)
{
	struct csl_fixture *f = csl_current;
	for (int i = 0; i < CSL_SOURCES; ++i) {
		if (source == &f->sources[i])
			return i;
	}
	return -1;
}

static int csl_canvas_index(const obs_canvas_t *canvas)
{
	struct csl_fixture *f = csl_current;
	for (int i = 0; i < 2; ++i) {
		if (canvas == &f->canvases[i])
			return i;
	}
	return -1;
}

static int csl_weak_index(const obs_weak_canvas_t *weak)
{
	struct csl_fixture *f = csl_current;
	for (int i = 0; i < 2; ++i) {
		if (weak == &f->weak[i])
			return i;
	}
	return -1;
}

static int csl_mutex_index(const pthread_mutex_t *mutex)
{
	struct csl_fixture *f = csl_current;
	if (mutex == &f->core.data.sources_mutex)
		return 9;
	for (int i = 0; i < 2; ++i) {
		if (mutex == &f->canvases[i].sources_mutex)
			return i;
	}
	return mutex ? 8 : -1;
}

static bool csl_is_scene(const obs_source_t *source)
{
	int i = csl_source_index(source);
	csl_log("is_scene s%d\n", i);
	return i >= 0 && (csl_current->scene_mask >> i & 1u);
}

static obs_source_t *csl_get_ref(obs_source_t *source)
{
	csl_log("get_ref s%d\n", csl_source_index(source));
	return source;
}

static obs_weak_canvas_t *csl_get_weak(obs_canvas_t *canvas)
{
	int i = csl_canvas_index(canvas);
	csl_log("get_weak c%d\n", i);
	return i >= 0 ? &csl_current->weak[i] : NULL;
}

static void csl_model_insert(size_t c, obs_source_t *source)
{
	struct csl_fixture *f = csl_current;
	if (c >= 2 || f->count[c] >= CSL_SOURCES || source->listed_in)
		abort();
	f->listed[c][f->count[c]++] = source;
	source->listed_in = &f->canvases[c];
}

static void csl_model_remove(size_t c, obs_source_t *source)
{
	struct csl_fixture *f = csl_current;
	size_t at = 0, n = 0;
	if (c >= 2 || source->listed_in != &f->canvases[c])
		abort();
	for (; at < f->count[c]; at++) {
		if (f->listed[c][at] != source)
			f->listed[c][n++] = f->listed[c][at];
	}
	f->count[c] = n;
	source->listed_in = NULL;
}

static void csl_insert_name(struct obs_context_data *context, pthread_mutex_t *mutex, void *pfirst)
{
	struct csl_fixture *f = csl_current;
	int c = csl_mutex_index(mutex);
	csl_log("insert_name s%d mutex=%d head=%s\n", csl_source_index((obs_source_t *)context), c,
		c >= 0 && c < 2 && pfirst == &f->canvases[c].sources ? "ok" : "other");
	context->mutex = mutex;
	csl_model_insert((size_t)c, (obs_source_t *)context);
}

static void csl_signal(const char *signal, obs_canvas_t *canvas, obs_source_t *source)
{
	struct csl_fixture *f = csl_current;
	int c = csl_canvas_index(canvas);
	csl_log("signal %s c%d s%d %s\n", signal, c, csl_source_index(source),
		source->listed_in == canvas ? "listed" : "unlisted");
	if ((f->mutate & CSL_FLIP_ON_SIGNAL) && c >= 0)
		f->canvases[c].flags ^= SCENE_REF;
}

static obs_canvas_t *csl_get_canvas(obs_weak_canvas_t *weak)
{
	struct csl_fixture *f = csl_current;
	int w = csl_weak_index(weak);
	bool alive = w >= 0 && f->alive[w];
	csl_log("get_canvas w%d -> %s\n", w, alive ? "canvas" : "null");
	return alive ? &f->canvases[w] : NULL;
}

static obs_weak_canvas_t *csl_own_weak(const obs_source_t *source)
{
	csl_log("own_weak w%d\n", csl_weak_index(source->canvas));
	return source->canvas;
}

static void csl_release_weak(obs_weak_canvas_t *weak)
{
	csl_log("release_weak w%d\n", csl_weak_index(weak));
}

static void csl_remove_name(struct obs_context_data *context, pthread_mutex_t *mutex, void *phead)
{
	struct csl_fixture *f = csl_current;
	int c = csl_mutex_index(mutex);
	csl_log("remove_name s%d mutex=%d head=%s\n", csl_source_index((obs_source_t *)context), c,
		c >= 0 && c < 2 && phead == &f->canvases[c].sources ? "ok" : "other");
	csl_model_remove((size_t)c, (obs_source_t *)context);
}

static void csl_release_source(obs_source_t *source)
{
	csl_log("release_source s%d\n", csl_source_index(source));
}

static bool csl_is_group(const obs_source_t *source)
{
	int i = csl_source_index(source);
	csl_log("is_group s%d\n", i);
	return i >= 0 && (csl_current->group_mask >> i & 1u);
}

static void csl_enum_scenes(obs_canvas_t *canvas, bool (*callback)(void *, obs_source_t *), void *param)
{
	struct csl_fixture *f = csl_current;
	csl_log("enum_scenes c%d\n", csl_canvas_index(canvas));
	for (int k = 0; k < CSL_SCENES; ++k) {
		if (!f->scenes[k].source)
			continue;
		if (!callback(param, f->scenes[k].source)) {
			csl_log("enum_scenes stopped\n");
			return;
		}
	}
}

static obs_scene_t *csl_scene_from_source(const obs_source_t *source)
{
	struct csl_fixture *f = csl_current;
	csl_log("scene_from s%d\n", csl_source_index(source));
	for (int k = 0; k < CSL_SCENES; ++k) {
		if (f->scenes[k].source == source)
			return &f->scenes[k];
	}
	return NULL;
}

static void csl_enum_items(obs_scene_t *scene, bool (*callback)(obs_scene_t *, obs_sceneitem_t *, void *), void *param)
{
	struct csl_fixture *f = csl_current;
	int k = scene ? (int)(scene - f->scenes) : -1;
	csl_log("enum_items %d\n", k);
	if (k < 0)
		return;
	for (int i = 0; i < CSL_ITEMS; ++i) {
		if (!f->items[k][i].source)
			continue;
		if (!callback(scene, &f->items[k][i], param)) {
			csl_log("enum_items stopped\n");
			return;
		}
	}
}

static void csl_item_remove(obs_sceneitem_t *item)
{
	struct csl_fixture *f = csl_current;
	ptrdiff_t at = item - &f->items[0][0];
	csl_log("item_remove %d/%d\n", (int)(at / CSL_ITEMS), (int)(at % CSL_ITEMS));
}

static void csl_release_canvas(obs_canvas_t *canvas)
{
	csl_log("release_canvas c%d\n", csl_canvas_index(canvas));
}

static obs_canvas_t *csl_hold_canvas(obs_canvas_t *canvas)
{
	int c = csl_canvas_index(canvas);
	csl_log("hold_canvas c%d\n", c);
	return c >= 0 && csl_current->alive[c] ? canvas : NULL;
}

static const char *const csl_names[CSL_SOURCES] = {"s0", "s1", "s2", "s3", "s4", "s5"};

/* `canvas_of`: each source's weak canvas (0, 1 or CSL_NONE); `canvas_mutex`:
 * a bit per source whose wait mutex is its canvas's (otherwise another one);
 * `scene_items`: per scene, the scene source then CSL_ITEMS item sources
 * (CSL_NONE for an empty slot; a scene with no source is not enumerated). */
void *oracle_csl_new(const uint8_t *canvas_of, unsigned canvas_mutex, unsigned scene_mask, unsigned group_mask,
		     const uint32_t *flags, const bool *alive, const uint8_t *scene_items, unsigned mutate);
void *oracle_csl_new(const uint8_t *canvas_of, unsigned canvas_mutex, unsigned scene_mask, unsigned group_mask,
		     const uint32_t *flags, const bool *alive, const uint8_t *scene_items, unsigned mutate)
{
	struct csl_fixture *f = bzalloc(sizeof(*f));
	for (int c = 0; c < 2; ++c) {
		f->canvases[c].flags = flags[c];
		f->alive[c] = alive[c];
		pthread_mutex_init(&f->canvases[c].sources_mutex, NULL);
	}
	for (int i = 0; i < CSL_SOURCES; ++i) {
		uint8_t c = canvas_of[i];
		pthread_mutex_init(&f->sources[i].context.rename_cache_mutex, NULL);
		f->sources[i].context.name = bstrdup(csl_names[i]);
		f->sources[i].canvas = c < 2 ? &f->weak[c] : NULL;
		f->sources[i].context.mutex = (canvas_mutex >> i & 1u) && c < 2 ? &f->canvases[c].sources_mutex
										: &f->other_mutex;
	}
	for (int k = 0; k < CSL_SCENES; ++k) {
		const uint8_t *row = scene_items + k * (CSL_ITEMS + 1);
		f->scenes[k].source = row[0] < CSL_SOURCES ? &f->sources[row[0]] : NULL;
		for (int i = 0; i < CSL_ITEMS; ++i) {
			uint8_t s = row[1 + i];
			f->items[k][i].source = s < CSL_SOURCES ? &f->sources[s] : NULL;
			f->items[k][i].parent = &f->scenes[k];
		}
	}
	f->scene_mask = scene_mask;
	f->group_mask = group_mask;
	f->mutate = mutate;
	return f;
}

void oracle_csl_select(void *handle);
void oracle_csl_select(void *handle)
{
	struct csl_fixture *f = handle;
	csl_current = f;
	csl_obs = &f->core;
}

void *oracle_csl_source(void *handle, unsigned index);
void *oracle_csl_source(void *handle, unsigned index)
{
	struct csl_fixture *f = handle;
	return &f->sources[index];
}

void *oracle_csl_weak(void *handle, unsigned index);
void *oracle_csl_weak(void *handle, unsigned index)
{
	struct csl_fixture *f = handle;
	return &f->weak[index];
}

void *oracle_csl_canvas(void *handle, unsigned index);
void *oracle_csl_canvas(void *handle, unsigned index)
{
	struct csl_fixture *f = handle;
	return &f->canvases[index];
}

/* Whether canvas `index` has a strong reference left; if not, its list is not
 * compared: the C leaves sources in it (#7744). */
bool oracle_csl_alive(void *handle, unsigned index);
bool oracle_csl_alive(void *handle, unsigned index)
{
	struct csl_fixture *f = handle;
	return f->alive[index];
}

/* The original's list of canvas `index`: put a source in, take every source out
 * and read it. */
void oracle_csl_model_insert(void *handle, unsigned index, void *source);
void oracle_csl_model_insert(void *handle, unsigned index, void *source)
{
	(void)handle;
	csl_model_insert(index, source);
}

void oracle_csl_model_clear(void *handle, unsigned index);
void oracle_csl_model_clear(void *handle, unsigned index)
{
	struct csl_fixture *f = handle;
	while (f->count[index])
		csl_model_remove(index, f->listed[index][0]);
}

void *oracle_csl_model_at(void *handle, unsigned index, size_t at);
void *oracle_csl_model_at(void *handle, unsigned index, size_t at)
{
	struct csl_fixture *f = handle;
	return at < f->count[index] ? f->listed[index][at] : NULL;
}

/* The threads that leave canvas `index` without a reference on it. */
uint32_t *oracle_csl_leavers(void *handle, unsigned index);
uint32_t *oracle_csl_leavers(void *handle, unsigned index)
{
	struct csl_fixture *f = handle;
	return &f->canvases[index].source_leavers;
}

/* A line of the test's own in the trace. */
void oracle_csl_note(const char *line);
void oracle_csl_note(const char *line)
{
	csl_log("%s\n", line);
}

/* The trace so far, then each source's weak canvas and wait mutex and the
 * canvas flags. */
const char *oracle_csl_trace(void *handle);
const char *oracle_csl_trace(void *handle)
{
	struct csl_fixture *f = handle;
	for (int i = 0; i < CSL_SOURCES; ++i)
		csl_log("s%d weak=w%d mutex=%d\n", i, csl_weak_index(f->sources[i].canvas),
			csl_mutex_index(f->sources[i].context.mutex));
	csl_log("flags=%u,%u\n", (unsigned)f->canvases[0].flags, (unsigned)f->canvases[1].flags);
	return f->trace;
}

void oracle_csl_free(void *handle);
void oracle_csl_free(void *handle)
{
	struct csl_fixture *f = handle;
	for (int c = 0; c < 2; ++c)
		pthread_mutex_destroy(&f->canvases[c].sources_mutex);
	for (int i = 0; i < CSL_SOURCES; ++i) {
		struct obs_context_data *context = &f->sources[i].context;
		pthread_mutex_destroy(&context->rename_cache_mutex);
		for (size_t n = 0; n < context->rename_cache.num; n++)
			bfree(context->rename_cache.array[n]);
		da_free(context->rename_cache);
		bfree(context->name);
	}
	bfree(f);
	csl_current = NULL;
	csl_obs = NULL;
}
