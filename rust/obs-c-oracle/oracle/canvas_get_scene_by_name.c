/* Tier 3: original extracted obs_canvas_get_scene_by_name() against the Rust
 * shim over real obs_canvas, obs_source, obs_weak_source and obs_scene layouts
 * with shared call recorders for source lookup, scene conversion and release.
 * No intentional differences; no global obs state is touched. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <string.h>

obs_scene_t *oracle_obs_canvas_get_scene_by_name(obs_canvas_t *canvas, const char *name);
obs_source_t *obs_canvas_get_scene_by_name_source(obs_canvas_t *canvas, const char *name);
obs_scene_t *obs_canvas_get_scene_by_name_from_source(const obs_source_t *source);
void obs_canvas_get_scene_by_name_release_source(obs_source_t *source);

#define obs_canvas_get_scene_by_name oracle_obs_canvas_get_scene_by_name
#define obs_canvas_get_source_by_name obs_canvas_get_scene_by_name_source
#define obs_scene_from_source obs_canvas_get_scene_by_name_from_source
#define obs_source_release obs_canvas_get_scene_by_name_release_source
#include "canvas-get-scene-by-name.inc"
#undef obs_source_release
#undef obs_scene_from_source
#undef obs_canvas_get_source_by_name
#undef obs_canvas_get_scene_by_name

#define CGSBN_CANVASES 2
#define CGSBN_ENTRIES 4
#define CGSBN_MAX_REPEATS 4
#define CGSBN_TRACE_CAP 32

/* Entry kind values shared with canvas_get_scene_by_name_parity.rs. */
#define CGSBN_KIND_SCENE 0
#define CGSBN_KIND_GROUP 1
#define CGSBN_KIND_INPUT 2
#define CGSBN_KIND_SCENE_NULL_DATA 3

struct cgsbn_event {
	uint32_t op;
	uint32_t arg_tag;
	uint32_t ret_tag;
	int64_t extra;
};

struct cgsbn_fixture {
	struct obs_canvas canvases[CGSBN_CANVASES];
	struct obs_source sources[CGSBN_ENTRIES];
	struct obs_weak_source controls[CGSBN_ENTRIES];
	struct obs_scene scenes[CGSBN_ENTRIES];
	unsigned entry_canvas[CGSBN_ENTRIES];
	const char *entry_name[CGSBN_ENTRIES];
	bool in_table[CGSBN_ENTRIES];
	const char *query_name;
	struct cgsbn_event trace[CGSBN_TRACE_CAP];
	size_t trace_len;
	bool trace_overflow;
};

#if defined(_MSC_VER)
static __declspec(thread) struct cgsbn_fixture *cgsbn_current;
#else
static _Thread_local struct cgsbn_fixture *cgsbn_current;
#endif

static uint32_t cgsbn_canvas_tag(const struct cgsbn_fixture *f, const obs_canvas_t *canvas)
{
	if (!canvas)
		return 0;
	for (uint32_t i = 0; i < CGSBN_CANVASES; ++i) {
		if (canvas == &f->canvases[i])
			return i + 1;
	}
	return 99;
}

static uint32_t cgsbn_source_tag(const struct cgsbn_fixture *f, const obs_source_t *source)
{
	if (!source)
		return 0;
	for (uint32_t i = 0; i < CGSBN_ENTRIES; ++i) {
		if (source == &f->sources[i])
			return i + 1;
	}
	return 99;
}

static uint32_t cgsbn_scene_tag(const struct cgsbn_fixture *f, const obs_scene_t *scene)
{
	if (!scene)
		return 0;
	for (uint32_t i = 0; i < CGSBN_ENTRIES; ++i) {
		if (scene == &f->scenes[i])
			return i + 1;
	}
	return 99;
}

static void cgsbn_record(struct cgsbn_fixture *f, uint32_t op, uint32_t arg_tag, uint32_t ret_tag, int64_t extra)
{
	if (f->trace_len < CGSBN_TRACE_CAP) {
		struct cgsbn_event *ev = &f->trace[f->trace_len++];
		ev->op = op;
		ev->arg_tag = arg_tag;
		ev->ret_tag = ret_tag;
		ev->extra = extra;
	} else {
		f->trace_overflow = true;
	}
}

obs_source_t *obs_canvas_get_scene_by_name_source(obs_canvas_t *canvas, const char *name)
{
	struct cgsbn_fixture *f = cgsbn_current;
	if (!f)
		return NULL;
	uint32_t ctag = cgsbn_canvas_tag(f, canvas);
	obs_source_t *found = NULL;
	if (ctag >= 1 && ctag <= CGSBN_CANVASES && name != NULL) {
		unsigned canvas_idx = ctag - 1;
		for (uint32_t i = 0; i < CGSBN_ENTRIES; ++i) {
			if (!f->in_table[i] || f->entry_canvas[i] != canvas_idx || !f->entry_name[i])
				continue;
			if (strcmp(f->entry_name[i], name) == 0 && os_atomic_load_long(&f->controls[i].ref.refs) >= 0) {
				os_atomic_inc_long(&f->controls[i].ref.refs);
				found = &f->sources[i];
				break;
			}
		}
	}
	int64_t name_match = (name == f->query_name) ? 1 : 0;
	cgsbn_record(f, 1, ctag, cgsbn_source_tag(f, found), name_match);
	return found;
}

obs_scene_t *obs_canvas_get_scene_by_name_from_source(const obs_source_t *source)
{
	struct cgsbn_fixture *f = cgsbn_current;
	if (!f)
		return NULL;
	obs_scene_t *scene = NULL;
	if (source && source->info.id && strcmp(source->info.id, "scene") == 0)
		scene = (obs_scene_t *)source->context.data;
	cgsbn_record(f, 2, cgsbn_source_tag(f, source), cgsbn_scene_tag(f, scene), 0);
	return scene;
}

void obs_canvas_get_scene_by_name_release_source(obs_source_t *source)
{
	struct cgsbn_fixture *f = cgsbn_current;
	if (!f)
		return;
	uint32_t stag = cgsbn_source_tag(f, source);
	int64_t after = -999;
	if (stag >= 1 && stag <= CGSBN_ENTRIES) {
		after = (int64_t)os_atomic_dec_long(&f->controls[stag - 1].ref.refs);
	}
	cgsbn_record(f, 3, stag, 0, after);
}

typedef obs_scene_t *(*canvas_get_scene_by_name_fn)(obs_canvas_t *, const char *);

static void cgsbn_init_fixture(struct cgsbn_fixture *f, const char *entry_name, const char *query_name,
			       uint32_t primary_kind, bool primary_in_table, bool duplicate_on_other_canvas,
			       long init_refs)
{
	memset(f, 0, sizeof(*f));
	f->query_name = query_name;
	for (uint32_t i = 0; i < CGSBN_ENTRIES; ++i) {
		f->sources[i].context.control = (obs_weak_object_t *)&f->controls[i];
		f->controls[i].source = &f->sources[i];
		f->controls[i].ref.refs = init_refs;
		f->controls[i].ref.weak_refs = 2;
		f->scenes[i].source = &f->sources[i];
	}

	/* Entry 0: configurable primary entry on canvas 0. */
	f->entry_canvas[0] = 0;
	f->entry_name[0] = entry_name;
	f->in_table[0] = primary_in_table;
	switch (primary_kind) {
	case CGSBN_KIND_SCENE:
		f->sources[0].info.id = "scene";
		f->sources[0].info.type = OBS_SOURCE_TYPE_SCENE;
		f->sources[0].context.data = &f->scenes[0];
		break;
	case CGSBN_KIND_GROUP:
		f->sources[0].info.id = "group";
		f->sources[0].info.type = OBS_SOURCE_TYPE_SCENE;
		f->sources[0].context.data = &f->scenes[0];
		break;
	case CGSBN_KIND_INPUT:
		f->sources[0].info.id = "input";
		f->sources[0].info.type = OBS_SOURCE_TYPE_INPUT;
		f->sources[0].context.data = NULL;
		break;
	default:
		f->sources[0].info.id = "scene";
		f->sources[0].info.type = OBS_SOURCE_TYPE_SCENE;
		f->sources[0].context.data = NULL;
		break;
	}

	/* Entry 1: optional same-name scene on canvas 1 (tests canvas isolation). */
	f->entry_canvas[1] = 1;
	f->entry_name[1] = entry_name;
	f->in_table[1] = duplicate_on_other_canvas;
	f->sources[1].info.id = "scene";
	f->sources[1].info.type = OBS_SOURCE_TYPE_SCENE;
	f->sources[1].context.data = &f->scenes[1];

	/* Entry 2: fixed group on canvas 0. */
	f->entry_canvas[2] = 0;
	f->entry_name[2] = "lookup group";
	f->in_table[2] = true;
	f->sources[2].info.id = "group";
	f->sources[2].info.type = OBS_SOURCE_TYPE_SCENE;
	f->sources[2].context.data = &f->scenes[2];

	/* Entry 3: fixed scene on canvas 1. */
	f->entry_canvas[3] = 1;
	f->entry_name[3] = "right scene";
	f->in_table[3] = true;
	f->sources[3].info.id = "scene";
	f->sources[3].info.type = OBS_SOURCE_TYPE_SCENE;
	f->sources[3].context.data = &f->scenes[3];
}

/* canvas_selector: 0 = canvas 0, 1 = canvas 1, 2 = NULL canvas. */
bool oracle_canvas_get_scene_by_name_probe(uint32_t canvas_selector, const char *entry_name, const char *query_name,
					   uint32_t primary_kind, bool primary_in_table, bool duplicate_on_other_canvas,
					   long init_refs, uint32_t repeats, canvas_get_scene_by_name_fn candidate);
bool oracle_canvas_get_scene_by_name_probe(uint32_t canvas_selector, const char *entry_name, const char *query_name,
					   uint32_t primary_kind, bool primary_in_table, bool duplicate_on_other_canvas,
					   long init_refs, uint32_t repeats, canvas_get_scene_by_name_fn candidate)
{
	if (repeats == 0 || repeats > CGSBN_MAX_REPEATS || !candidate)
		return false;

	struct cgsbn_fixture fixtures[2];
	uint32_t returns[2][CGSBN_MAX_REPEATS];
	long final_refs[2][CGSBN_ENTRIES];
	long final_weak[2][CGSBN_ENTRIES];
	bool unchanged[2] = {false, false};

	memset(returns, 0, sizeof(returns));
	for (unsigned side = 0; side < 2; ++side) {
		struct cgsbn_fixture *f = &fixtures[side];
		cgsbn_init_fixture(f, entry_name, query_name, primary_kind, primary_in_table, duplicate_on_other_canvas,
				   init_refs);
		struct obs_canvas canvases_before[CGSBN_CANVASES];
		struct obs_source sources_before[CGSBN_ENTRIES];
		struct obs_scene scenes_before[CGSBN_ENTRIES];
		memcpy(canvases_before, f->canvases, sizeof(canvases_before));
		memcpy(sources_before, f->sources, sizeof(sources_before));
		memcpy(scenes_before, f->scenes, sizeof(scenes_before));

		obs_canvas_t *canvas = NULL;
		if (canvas_selector == 0)
			canvas = &f->canvases[0];
		else if (canvas_selector == 1)
			canvas = &f->canvases[1];

		canvas_get_scene_by_name_fn fn = side ? candidate : oracle_obs_canvas_get_scene_by_name;
		cgsbn_current = f;
		for (uint32_t r = 0; r < repeats; ++r) {
			obs_scene_t *scene = fn(canvas, query_name);
			returns[side][r] = cgsbn_scene_tag(f, scene);
		}
		cgsbn_current = NULL;

		for (uint32_t i = 0; i < CGSBN_ENTRIES; ++i) {
			final_refs[side][i] = os_atomic_load_long(&f->controls[i].ref.refs);
			final_weak[side][i] = os_atomic_load_long(&f->controls[i].ref.weak_refs);
		}
		unchanged[side] = !f->trace_overflow &&
				  memcmp(canvases_before, f->canvases, sizeof(canvases_before)) == 0 &&
				  memcmp(sources_before, f->sources, sizeof(sources_before)) == 0 &&
				  memcmp(scenes_before, f->scenes, sizeof(scenes_before)) == 0;
	}

	return unchanged[0] && unchanged[1] && fixtures[0].trace_len == fixtures[1].trace_len &&
	       memcmp(returns[0], returns[1], sizeof(returns[0])) == 0 &&
	       memcmp(final_refs[0], final_refs[1], sizeof(final_refs[0])) == 0 &&
	       memcmp(final_weak[0], final_weak[1], sizeof(final_weak[0])) == 0 &&
	       memcmp(fixtures[0].trace, fixtures[1].trace, fixtures[0].trace_len * sizeof(struct cgsbn_event)) == 0;
}
