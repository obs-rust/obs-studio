/* Tier 3: the unchanged extracted obs_source_video_render()
 * (libobs/obs-source-video-render.c.h: with source_render_video(),
 * source_draw_route() and get_type_format()), renamed
 * oracle_obs_source_video_render, against the Rust export, over the real
 * source layout. The route decisions it asks are the oracle's original C
 * (source_render_route.c).
 *
 * The production adapters the Rust export calls
 * (libobs/obs-source-video-render-fields.c.h) are compiled here under their
 * real names, the one definition of each in the test binaries. Both they
 * and the original go through the same stand-ins: the validity check, the
 * reference and its release, the skip, the deinterlace and async updates
 * and the five draws log one event each, with the node they were given,
 * the references held and every node's rendering_filter at that moment.
 * The fields are the real ones of noise-filled sources. The filter chain's
 * stand-in sets rendering_filter on its source, draws the case's first
 * filter through the side's own entry (the C original or the Rust export)
 * and clears it, as obs_source_render_filters() does. Outside a run the validity
 * stand-in reports to oracle/view.c instead (its sources are not obs_source
 * layouts). With the clobber bits set the
 * update stand-ins also rewrite fields, so a field read in another place
 * than the C's shows. The log is per thread.
 *
 * Each side of a case (0 the C, 1 the Rust) has its own nodes, so the two
 * can be compared by token and byte for byte afterwards. */
#define _NO_CRT_STDIO_INLINE
#include <stddef.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define VR_NODES 4
#define VR_EVENTS 64
/* how many references the stand-in hands out at once: deeper is a source
 * being destroyed, so a loop of filter targets ends */
#define VR_DEPTH 4
/* the token of NULL, and of a pointer that is none of the side's nodes */
#define VR_NULL -1
#define VR_FOREIGN 99

enum vr_kind {
	VR_VALID = 1,
	VR_GET_REF,
	VR_RELEASE,
	VR_SKIP,
	VR_DEINTERLACE_UPDATE,
	VR_UPDATE_ASYNC,
	VR_FILTERS,
	VR_FILTERS_END,
	VR_MAIN,
	VR_DEINTERLACE,
	VR_ASYNC,
	VR_MARKER_BEGIN,
	VR_MARKER_END,
};

struct oracle_vr_event {
	uint32_t kind;
	int32_t node;
	int32_t depth;
	/* bit i: node i's rendering_filter */
	int32_t rendering;
	/* the validity check: whether it named the function and "source" */
	int32_t a;
};

struct oracle_vr_log {
	uint32_t events;
	struct oracle_vr_event event[VR_EVENTS];
};

/* One node. A link of -1 is NULL. Mirrored by the parity test. */
struct oracle_vr_node {
	int32_t type;
	uint32_t flags;
	int32_t filter_parent;
	/* the first filter the chain's stand-in draws; filters.num is 1 with
	 * one, else 0 */
	int32_t first_filter;
	int32_t filter_target;
	int32_t deinterlace_mode;
	bool rendering_filter;
	bool has_data;
	bool enabled;
	bool video_render;
	/* obs_source_get_ref() gives NULL */
	bool dying;
};

/* A case: the nodes, the one the render starts at (-1: NULL), the noise
 * byte the sources are filled with and the clobber bits. Mirrored by the
 * parity test. */
struct oracle_vr_spec {
	struct oracle_vr_node node[VR_NODES];
	int32_t entry;
	uint32_t noise;
	/* the async update flips: bit 0 enabled, bit 1 context.data, bit 2
	 * filters.num, bit 3 rendering_filter, bit 4 video_render, bit 5
	 * filter_target (NULL or node 3), bit 6 the deinterlace mode, bit 7
	 * filter_parent (NULL or node 0); bit 8: the deinterlace update flips
	 * the deinterlace mode */
	uint32_t clobber;
};

typedef void (*vr_entry_fn)(obs_source_t *source);

struct vr_side {
	struct obs_source *nodes;
	int32_t refs[VR_NODES];
};

static THREAD_LOCAL struct vr_side vr_sides[2];
static THREAD_LOCAL struct oracle_vr_spec vr_spec;
static THREAD_LOCAL struct oracle_vr_log vr_log;
static THREAD_LOCAL struct vr_side *vr_watched;
static THREAD_LOCAL vr_entry_fn vr_entry;
static THREAD_LOCAL int32_t vr_depth;

/* context.data of a node with data: never dereferenced */
static char vr_data;

/* a video_render to point at; never called */
static void vr_video_render_cb(void *data, gs_effect_t *effect)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(effect);
}

static int32_t vr_token(const void *p)
{
	if (!p)
		return VR_NULL;
	if (!vr_watched)
		return VR_FOREIGN;
	const struct obs_source *s = p;
	if (s >= vr_watched->nodes && s < vr_watched->nodes + VR_NODES)
		return (int32_t)(s - vr_watched->nodes);
	return VR_FOREIGN;
}

static obs_source_t *vr_node(int32_t token)
{
	if (!vr_watched || token < 0 || token >= VR_NODES)
		return NULL;
	return &vr_watched->nodes[token];
}

static void vr_record(uint32_t kind, const void *source, int32_t a)
{
	if (vr_log.events >= VR_EVENTS)
		return;
	struct oracle_vr_event *e = &vr_log.event[vr_log.events++];
	e->kind = kind;
	e->node = vr_token(source);
	e->depth = vr_depth;
	e->rendering = 0;
	for (int32_t i = 0; vr_watched && i < VR_NODES; i++) {
		if (vr_watched->nodes[i].rendering_filter)
			e->rendering |= 1 << i;
	}
	e->a = a;
}

/* ------------------------------------------------------------------------ */
/* the stand-ins */

void oracle_view_render_step(const obs_source_t *source);

/* Outside a run of this file's parity test the source is a view oracle's
 * (oracle/view.c): the check traces its render there and fails, so the
 * export reads nothing of it. */
static bool vr_object_valid(const void *obj, const char *f, const char *t)
{
	if (!vr_watched) {
		oracle_view_render_step(obj);
		return false;
	}
	const bool named = f && t && strcmp(f, "obs_source_video_render") == 0 && strcmp(t, "source") == 0;
	vr_record(VR_VALID, obj, named ? 1 : 0);
	return obj != NULL;
}

static obs_source_t *vr_get_ref(obs_source_t *source)
{
	vr_record(VR_GET_REF, source, 0);
	const int32_t n = vr_token(source);
	if (n < 0 || n >= VR_NODES || vr_spec.node[n].dying || vr_depth >= VR_DEPTH)
		return NULL;
	vr_depth++;
	vr_watched->refs[n]++;
	return source;
}

/* The target with a reference; the real one takes the parent's lock, which
 * these nodes do not have. */
static obs_source_t *vr_get_target_ref(obs_source_t *filter)
{
	return vr_get_ref(filter->filter_target);
}

static void vr_release(obs_source_t *source)
{
	const int32_t n = vr_token(source);
	if (n >= 0 && n < VR_NODES) {
		vr_depth--;
		vr_watched->refs[n]--;
	}
	vr_record(VR_RELEASE, source, 0);
}

static void vr_skip(obs_source_t *source)
{
	vr_record(VR_SKIP, source, 0);
}

static void vr_deinterlace_update(obs_source_t *source)
{
	vr_record(VR_DEINTERLACE_UPDATE, source, 0);
	if (vr_spec.clobber & 256)
		source->deinterlace_mode = source->deinterlace_mode ? OBS_DEINTERLACE_MODE_DISABLE
								    : OBS_DEINTERLACE_MODE_DISCARD;
}

static void vr_update_async(obs_source_t *source)
{
	vr_record(VR_UPDATE_ASYNC, source, 0);
	const uint32_t c = vr_spec.clobber;
	if (c & 1)
		source->enabled = !source->enabled;
	if (c & 2)
		source->context.data = source->context.data ? NULL : &vr_data;
	if (c & 4) {
		source->filters.num = source->filters.num ? 0 : 1;
		source->filters_published = (long)source->filters.num;
	}
	if (c & 8)
		source->rendering_filter = !source->rendering_filter;
	if (c & 16)
		source->info.video_render = source->info.video_render ? NULL : vr_video_render_cb;
	if (c & 32)
		source->filter_target = source->filter_target ? NULL : vr_node(3);
	if (c & 64)
		source->deinterlace_mode = source->deinterlace_mode ? OBS_DEINTERLACE_MODE_DISABLE
								    : OBS_DEINTERLACE_MODE_DISCARD;
	if (c & 128)
		source->filter_parent = source->filter_parent ? NULL : vr_node(0);
}

/* obs_source_render_filters(): rendering_filter set around the first
 * filter's render, through the side's own entry. */
static void vr_render_filters(obs_source_t *source)
{
	const int32_t n = vr_token(source);
	vr_record(VR_FILTERS, source, 0);
	obs_source_t *first = n >= 0 && n < VR_NODES ? vr_node(vr_spec.node[n].first_filter) : NULL;
	source->rendering_filter = true;
	vr_entry(first);
	source->rendering_filter = false;
	vr_record(VR_FILTERS_END, source, 0);
}

static void vr_main(obs_source_t *source)
{
	vr_record(VR_MAIN, source, 0);
}

static void vr_deinterlace(obs_source_t *source)
{
	vr_record(VR_DEINTERLACE, source, 0);
}

static void vr_async(obs_source_t *source)
{
	vr_record(VR_ASYNC, source, 0);
}

/* ------------------------------------------------------------------------ */
/* the original and the production adapters, over the stand-ins */

#define obs_object_valid vr_object_valid
#define obs_source_get_ref vr_get_ref
#define obs_source_release vr_release
#define obs_filter_get_target_ref vr_get_target_ref
#define obs_source_skip_video_filter vr_skip
#define deinterlace_update_async_video vr_deinterlace_update
#define obs_source_update_async_video vr_update_async
#define obs_source_video_render_render_filters vr_render_filters
#define obs_source_video_render_main_render vr_main
#define deinterlace_render vr_deinterlace
#define obs_source_render_async_video vr_async

#define obs_source_video_render oracle_obs_source_video_render
/* Function-like, so the enum tag obs_source_render_route_draw, which shares
 * a function's name, keeps its own. */
#define obs_source_render_route_video_reads_flags(type) oracle_obs_source_render_route_video_reads_flags(type)
#define obs_source_render_route_video_none(type, flags) oracle_obs_source_render_route_video_none(type, flags)
#define obs_source_render_route_async_reads_flags(type) oracle_obs_source_render_route_async_reads_flags(type)
#define obs_source_render_route_async_reads_rendering_filter(type, flags) \
	oracle_obs_source_render_route_async_reads_rendering_filter(type, flags)
#define obs_source_render_route_async_update(type, flags, rendering_filter) \
	oracle_obs_source_render_route_async_update(type, flags, rendering_filter)
#define obs_source_render_route_reads_enabled(has_data) oracle_obs_source_render_route_reads_enabled(has_data)
#define obs_source_render_route_inactive(has_data, enabled) oracle_obs_source_render_route_inactive(has_data, enabled)
#define obs_source_render_route_draw(has_filters) oracle_obs_source_render_route_draw(has_filters)
#define obs_source_render_route_draw_next(step, value) oracle_obs_source_render_route_draw_next(step, value)

bool oracle_obs_source_render_route_video_reads_flags(int type);
bool oracle_obs_source_render_route_video_none(int type, uint32_t flags);
bool oracle_obs_source_render_route_async_reads_flags(int type);
bool oracle_obs_source_render_route_async_reads_rendering_filter(int type, uint32_t flags);
bool oracle_obs_source_render_route_async_update(int type, uint32_t flags, bool rendering_filter);
bool oracle_obs_source_render_route_reads_enabled(bool has_data);
bool oracle_obs_source_render_route_inactive(bool has_data, bool enabled);
enum obs_source_render_route_draw oracle_obs_source_render_route_draw(bool has_filters);
enum obs_source_render_route_draw oracle_obs_source_render_route_draw_next(enum obs_source_render_route_draw step,
									   bool value);
void oracle_obs_source_video_render(obs_source_t *source);

#include "source-video-render.inc"

#undef obs_source_render_route_draw_next
#undef obs_source_render_route_draw
#undef obs_source_render_route_inactive
#undef obs_source_render_route_reads_enabled
#undef obs_source_render_route_async_update
#undef obs_source_render_route_async_reads_rendering_filter
#undef obs_source_render_route_async_reads_flags
#undef obs_source_render_route_video_none
#undef obs_source_render_route_video_reads_flags
#undef obs_source_video_render

#include "source-video-render-fields.inc"

#undef obs_source_render_async_video
#undef deinterlace_render
#undef obs_source_video_render_main_render
#undef obs_source_video_render_render_filters
#undef obs_source_update_async_video
#undef deinterlace_update_async_video
#undef obs_source_skip_video_filter
#undef obs_filter_get_target_ref
#undef obs_source_release
#undef obs_source_get_ref
#undef obs_object_valid

/* ------------------------------------------------------------------------ */
/* the fixtures */

/* Side `side`'s nodes, noise-filled and set to `spec` (which also becomes
 * the stand-ins' script). */
void oracle_vr_new(const struct oracle_vr_spec *spec, int side);
void oracle_vr_new(const struct oracle_vr_spec *spec, int side)
{
	struct vr_side *s = &vr_sides[side ? 1 : 0];
	struct vr_side *watched = vr_watched;

	vr_spec = *spec;
	s->nodes = bmalloc(sizeof(struct obs_source) * VR_NODES);
	memset(s->nodes, (int)(spec->noise & 0xff), sizeof(struct obs_source) * VR_NODES);
	memset(s->refs, 0, sizeof(s->refs));
	vr_watched = s;
	for (int32_t i = 0; i < VR_NODES; i++) {
		const struct oracle_vr_node *n = &spec->node[i];
		struct obs_source *source = &s->nodes[i];
		source->info.type = (enum obs_source_type)n->type;
		source->info.output_flags = n->flags;
		source->info.video_render = n->video_render ? vr_video_render_cb : NULL;
		source->filter_parent = vr_node(n->filter_parent);
		source->filter_target = vr_node(n->filter_target);
		source->filters.num = n->first_filter >= 0 ? 1 : 0;
		source->filters_published = (long)source->filters.num;
		source->deinterlace_mode = (enum obs_deinterlace_mode)n->deinterlace_mode;
		source->rendering_filter = n->rendering_filter;
		source->context.data = n->has_data ? &vr_data : NULL;
		source->enabled = n->enabled;
	}
	vr_watched = watched;
}

void oracle_vr_free(int side);
void oracle_vr_free(int side)
{
	struct vr_side *s = &vr_sides[side ? 1 : 0];
	if (!s->nodes)
		return;
	if (vr_watched == s)
		vr_watched = NULL;
	bfree(s->nodes);
	s->nodes = NULL;
}

/* Run side `side` from the case's entry through `entry`, the log cleared
 * first. */
void oracle_vr_run(int side, vr_entry_fn entry);
void oracle_vr_run(int side, vr_entry_fn entry)
{
	vr_watched = &vr_sides[side ? 1 : 0];
	vr_entry = entry;
	vr_depth = 0;
	memset(&vr_log, 0, sizeof(vr_log));
	entry(vr_node(vr_spec.entry));
	vr_entry = NULL;
}

/* The original, as the C reference runs it. */
vr_entry_fn oracle_vr_original(void);
vr_entry_fn oracle_vr_original(void)
{
	return oracle_obs_source_video_render;
}

void oracle_vr_log(struct oracle_vr_log *out);
void oracle_vr_log(struct oracle_vr_log *out)
{
	*out = vr_log;
}

size_t oracle_vr_events(void);
size_t oracle_vr_events(void)
{
	return VR_EVENTS;
}

/* A side's references still held per node (0 when balanced). */
void oracle_vr_refs(int side, int32_t *out);
void oracle_vr_refs(int side, int32_t *out)
{
	memcpy(out, vr_sides[side ? 1 : 0].refs, sizeof(vr_sides[0].refs));
}

/* Whether the two sides' nodes are byte for byte the same, their links
 * compared by token. */
bool oracle_vr_same(void);
bool oracle_vr_same(void)
{
	const size_t size = sizeof(struct obs_source) * VR_NODES;
	struct obs_source *x = bmemdup(vr_sides[0].nodes, size);
	struct obs_source *y = bmemdup(vr_sides[1].nodes, size);
	struct vr_side *watched = vr_watched;
	for (int32_t i = 0; i < VR_NODES; i++) {
		vr_watched = &vr_sides[0];
		x[i].filter_parent = (obs_source_t *)(intptr_t)vr_token(x[i].filter_parent);
		x[i].filter_target = (obs_source_t *)(intptr_t)vr_token(x[i].filter_target);
		vr_watched = &vr_sides[1];
		y[i].filter_parent = (obs_source_t *)(intptr_t)vr_token(y[i].filter_parent);
		y[i].filter_target = (obs_source_t *)(intptr_t)vr_token(y[i].filter_target);
	}
	vr_watched = watched;
	bool same = memcmp(x, y, size) == 0;
	bfree(x);
	bfree(y);
	return same;
}
