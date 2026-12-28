/* Tier 3: the unchanged extracted obs_source_render_filters() and
 * obs_source_main_render() (libobs/obs-source-video-render-draws.c.h), with
 * their hidden wrappers renamed oracle_obs_source_video_render_render_filters
 * and oracle_obs_source_video_render_main_render, against the Rust exports,
 * over the real source layout. The route decisions they ask are the
 * oracle's original C (source_render_route.c).
 *
 * The production adapters the Rust exports call
 * (libobs/obs-source-video-render-draws-fields.c.h) are compiled here under
 * their real names, the one definition of each in the test binaries. Both
 * they and the original go through the same stand-ins: filter_mutex's lock
 * and unlock, the reference and its release, obs_source_video_render(),
 * the linear sRGB flag, obs_source_default_render(), gs_get_effect() and
 * source_render() log one event each, with the node they were given (or
 * the value), the references held and node 0's rendering_filter at that
 * moment. The fields are the real ones of noise-filled sources. With the
 * clobber bits set the stand-ins also rewrite fields and the flag, so a
 * field read in another place than the C's shows. The log is per thread.
 *
 * Each side of a case (0 the C, 1 the Rust) has its own nodes, so the two
 * can be compared by token and byte for byte afterwards. */
#define _NO_CRT_STDIO_INLINE
#include <stddef.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define VRD_NODES 3
#define VRD_EVENTS 32
/* the token of NULL, and of a pointer that is none of the side's nodes */
#define VRD_NULL -1
#define VRD_FOREIGN 99

enum vrd_kind {
	VRD_LOCK = 1,
	VRD_UNLOCK,
	VRD_GET_REF,
	VRD_RELEASE,
	VRD_VIDEO_RENDER,
	VRD_GET_LINEAR_SRGB,
	VRD_SET_LINEAR_SRGB,
	VRD_DEFAULT_RENDER,
	VRD_GET_EFFECT,
	VRD_SOURCE_RENDER,
};

struct oracle_vrd_event {
	uint32_t kind;
	int32_t node;
	/* the references held, over every node */
	int32_t refs;
	/* node 0's rendering_filter */
	int32_t rendering;
	/* the linear sRGB flag, or for source_render() the effect's token
	 * (0 NULL, 1 the effect, VRD_FOREIGN another) */
	int32_t a;
};

struct oracle_vrd_log {
	uint32_t events;
	struct oracle_vrd_event event[VRD_EVENTS];
};

/* A case: node 0 is the source drawn, nodes 1 and 2 its filters (node 2
 * also its filter parent when it has one). Mirrored by the parity test. */
struct oracle_vrd_spec {
	uint32_t flags;
	/* filters.num of node 0, 0 to 2; filters.array is NULL for 0 */
	uint32_t filters;
	bool filter_parent;
	/* filters.array[0] is NULL */
	bool null_first;
	bool has_data;
	bool rendering_filter;
	/* obs_source_get_ref() gives NULL for node i */
	bool dying[VRD_NODES];
	/* gs_get_linear_srgb() before the draw */
	bool linear_srgb;
	/* gs_get_effect() gives an effect, else NULL */
	bool effect;
	uint32_t noise;
	/* bit 0: the lock moves node 2 to filters.array[0]; bit 1: the unlock
	 * does; bit 2: obs_source_video_render() flips node 0's
	 * rendering_filter; bits 3 to 5: gs_get_linear_srgb() flips node 0's
	 * OBS_SOURCE_SRGB and OBS_SOURCE_CUSTOM_DRAW flags (3), filter_parent
	 * (4) and filters.num between 0 and 1 (5); bit 6:
	 * gs_set_linear_srgb(false) flips context.data; bit 7: the draws flip
	 * the linear sRGB flag; bit 8: the draws flip node 0's
	 * OBS_SOURCE_SRGB; bit 9: gs_get_effect() flips context.data */
	uint32_t clobber;
};

typedef void (*vrd_entry_fn)(obs_source_t *source);

struct vrd_side {
	struct obs_source *nodes;
	obs_source_t *filters[2];
	int32_t refs[VRD_NODES];
	bool linear_srgb;
};

static THREAD_LOCAL struct vrd_side vrd_sides[2];
static THREAD_LOCAL struct oracle_vrd_spec vrd_spec;
static THREAD_LOCAL struct oracle_vrd_log vrd_log;
static THREAD_LOCAL struct vrd_side *vrd_watched;

/* context.data of a node with data, and the current effect: never
 * dereferenced */
static char vrd_data;
static char vrd_effect;

static int32_t vrd_token(const void *p)
{
	if (!p)
		return VRD_NULL;
	if (!vrd_watched)
		return VRD_FOREIGN;
	const struct obs_source *s = p;
	if (s >= vrd_watched->nodes && s < vrd_watched->nodes + VRD_NODES)
		return (int32_t)(s - vrd_watched->nodes);
	return VRD_FOREIGN;
}

static obs_source_t *vrd_node(int32_t token)
{
	if (!vrd_watched || token < 0 || token >= VRD_NODES)
		return NULL;
	return &vrd_watched->nodes[token];
}

static void vrd_record(uint32_t kind, int32_t node, int32_t a)
{
	if (vrd_log.events >= VRD_EVENTS)
		return;
	struct oracle_vrd_event *e = &vrd_log.event[vrd_log.events++];
	e->kind = kind;
	e->node = node;
	e->refs = 0;
	for (int32_t i = 0; vrd_watched && i < VRD_NODES; i++)
		e->refs += vrd_watched->refs[i];
	e->rendering = vrd_watched && vrd_watched->nodes[0].rendering_filter ? 1 : 0;
	e->a = a;
}

/* ------------------------------------------------------------------------ */
/* the stand-ins */

static int32_t vrd_mutex_token(pthread_mutex_t *mutex)
{
	for (int32_t i = 0; vrd_watched && i < VRD_NODES; i++) {
		if (mutex == &vrd_watched->nodes[i].filter_mutex)
			return i;
	}
	return VRD_FOREIGN;
}

static void vrd_move_node_2_first(void)
{
	struct obs_source *source = vrd_node(0);
	if (source && source->filters.array)
		source->filters.array[0] = vrd_node(2);
}

static int vrd_lock(pthread_mutex_t *mutex)
{
	vrd_record(VRD_LOCK, vrd_mutex_token(mutex), 0);
	if (vrd_spec.clobber & 1)
		vrd_move_node_2_first();
	return 0;
}

static int vrd_unlock(pthread_mutex_t *mutex)
{
	vrd_record(VRD_UNLOCK, vrd_mutex_token(mutex), 0);
	if (vrd_spec.clobber & 2)
		vrd_move_node_2_first();
	return 0;
}

static obs_source_t *vrd_get_ref(obs_source_t *source)
{
	const int32_t n = vrd_token(source);
	vrd_record(VRD_GET_REF, n, 0);
	if (n < 0 || n >= VRD_NODES || vrd_spec.dying[n])
		return NULL;
	vrd_watched->refs[n]++;
	return source;
}

static void vrd_release(obs_source_t *source)
{
	const int32_t n = vrd_token(source);
	if (n >= 0 && n < VRD_NODES)
		vrd_watched->refs[n]--;
	vrd_record(VRD_RELEASE, n, 0);
}

static void vrd_video_render(obs_source_t *source)
{
	vrd_record(VRD_VIDEO_RENDER, vrd_token(source), 0);
	struct obs_source *s = vrd_node(0);
	if (s && (vrd_spec.clobber & 4))
		s->rendering_filter = !s->rendering_filter;
}

static bool vrd_get_linear_srgb(void)
{
	const bool value = vrd_watched && vrd_watched->linear_srgb;
	vrd_record(VRD_GET_LINEAR_SRGB, VRD_NULL, value);
	struct obs_source *s = vrd_node(0);
	if (s) {
		const uint32_t c = vrd_spec.clobber;
		if (c & 8)
			s->info.output_flags ^= OBS_SOURCE_SRGB | OBS_SOURCE_CUSTOM_DRAW;
		if (c & 16)
			s->filter_parent = s->filter_parent ? NULL : vrd_node(2);
		if (c & 32) {
			s->filters.num = s->filters.num ? 0 : 1;
			s->filters_published = (long)s->filters.num;
		}
	}
	return value;
}

static void vrd_set_linear_srgb(bool linear_srgb)
{
	if (vrd_watched)
		vrd_watched->linear_srgb = linear_srgb;
	vrd_record(VRD_SET_LINEAR_SRGB, VRD_NULL, linear_srgb);
	struct obs_source *s = vrd_node(0);
	if (s && !linear_srgb && (vrd_spec.clobber & 64))
		s->context.data = s->context.data ? NULL : &vrd_data;
}

/* What both draws do to the state with bits 7 and 8. */
static void vrd_draw_clobbers(void)
{
	struct obs_source *s = vrd_node(0);
	if (vrd_watched && (vrd_spec.clobber & 128))
		vrd_watched->linear_srgb = !vrd_watched->linear_srgb;
	if (s && (vrd_spec.clobber & 256))
		s->info.output_flags ^= OBS_SOURCE_SRGB;
}

static void vrd_default_render(obs_source_t *source)
{
	vrd_record(VRD_DEFAULT_RENDER, vrd_token(source), vrd_watched && vrd_watched->linear_srgb);
	vrd_draw_clobbers();
}

static gs_effect_t *vrd_get_effect(void)
{
	vrd_record(VRD_GET_EFFECT, VRD_NULL, 0);
	struct obs_source *s = vrd_node(0);
	if (s && (vrd_spec.clobber & 512))
		s->context.data = s->context.data ? NULL : &vrd_data;
	return vrd_spec.effect ? (gs_effect_t *)&vrd_effect : NULL;
}

static void vrd_source_render(obs_source_t *source, gs_effect_t *effect)
{
	const int32_t token = !effect ? 0 : (void *)effect == (void *)&vrd_effect ? 1 : VRD_FOREIGN;
	vrd_record(VRD_SOURCE_RENDER, vrd_token(source), token);
	vrd_draw_clobbers();
}

/* ------------------------------------------------------------------------ */
/* the original and the production adapters, over the stand-ins */

/* The mingw build renames every pthread function on the command line
 * (w32-pthreads): keep that name for the rest of the file and use the
 * recorders only for the original and the adapters. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock vrd_lock
#define pthread_mutex_unlock vrd_unlock
#define obs_source_get_ref vrd_get_ref
#define obs_source_release vrd_release
#define obs_source_video_render vrd_video_render
#define gs_get_linear_srgb vrd_get_linear_srgb
#define gs_set_linear_srgb vrd_set_linear_srgb
#define obs_source_default_render vrd_default_render
#define gs_get_effect vrd_get_effect
#define obs_source_default_render_source_render vrd_source_render

#define obs_source_video_render_render_filters oracle_obs_source_video_render_render_filters
#define obs_source_video_render_main_render oracle_obs_source_video_render_main_render
#define obs_source_render_route_main_custom_draw oracle_obs_source_render_route_main_custom_draw
#define obs_source_render_route_main_srgb_aware oracle_obs_source_render_route_main_srgb_aware
#define obs_source_render_route_main_reads_filters oracle_obs_source_render_route_main_reads_filters
#define obs_source_render_route_main_default_effect oracle_obs_source_render_route_main_default_effect

bool oracle_obs_source_render_route_main_custom_draw(uint32_t flags);
bool oracle_obs_source_render_route_main_srgb_aware(uint32_t flags);
bool oracle_obs_source_render_route_main_reads_filters(bool has_filter_parent);
bool oracle_obs_source_render_route_main_default_effect(uint32_t flags, bool has_filter_parent, bool has_filters);

#include "source-video-render-draws.inc"

#undef obs_source_render_route_main_default_effect
#undef obs_source_render_route_main_reads_filters
#undef obs_source_render_route_main_srgb_aware
#undef obs_source_render_route_main_custom_draw
#undef obs_source_video_render_main_render
#undef obs_source_video_render_render_filters

#include "source-video-render-draws-fields.inc"

#undef obs_source_default_render_source_render
#undef gs_get_effect
#undef obs_source_default_render
#undef gs_set_linear_srgb
#undef gs_get_linear_srgb
#undef obs_source_video_render
#undef obs_source_release
#undef obs_source_get_ref
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

/* ------------------------------------------------------------------------ */
/* the fixtures */

/* Side `side`'s nodes, noise-filled and set to `spec` (which also becomes
 * the stand-ins' script). */
void oracle_vrd_new(const struct oracle_vrd_spec *spec, int side);
void oracle_vrd_new(const struct oracle_vrd_spec *spec, int side)
{
	struct vrd_side *s = &vrd_sides[side ? 1 : 0];
	struct vrd_side *watched = vrd_watched;

	vrd_spec = *spec;
	s->nodes = bmalloc(sizeof(struct obs_source) * VRD_NODES);
	memset(s->nodes, (int)(spec->noise & 0xff), sizeof(struct obs_source) * VRD_NODES);
	memset(s->refs, 0, sizeof(s->refs));
	s->linear_srgb = spec->linear_srgb;
	vrd_watched = s;
	s->filters[0] = spec->null_first ? NULL : vrd_node(1);
	s->filters[1] = vrd_node(2);
	for (int32_t i = 0; i < VRD_NODES; i++) {
		struct obs_source *source = &s->nodes[i];
		source->info.output_flags = OBS_SOURCE_VIDEO;
		source->filter_parent = vrd_node(0);
		source->filters.array = NULL;
		source->filters.num = 0;
		source->filters_published = (long)source->filters.num;
		source->context.data = &vrd_data;
		source->rendering_filter = false;
	}
	struct obs_source *source = &s->nodes[0];
	source->info.output_flags = spec->flags;
	source->filter_parent = spec->filter_parent ? vrd_node(2) : NULL;
	source->filters.num = spec->filters > 2 ? 2 : spec->filters;
	source->filters_published = (long)source->filters.num;
	source->filters.array = source->filters.num ? s->filters : NULL;
	source->context.data = spec->has_data ? &vrd_data : NULL;
	source->rendering_filter = spec->rendering_filter;
	vrd_watched = watched;
}

void oracle_vrd_free(int side);
void oracle_vrd_free(int side)
{
	struct vrd_side *s = &vrd_sides[side ? 1 : 0];
	if (!s->nodes)
		return;
	if (vrd_watched == s)
		vrd_watched = NULL;
	bfree(s->nodes);
	s->nodes = NULL;
}

/* Run side `side` on node 0 through `entry`, the log cleared first. */
void oracle_vrd_run(int side, vrd_entry_fn entry);
void oracle_vrd_run(int side, vrd_entry_fn entry)
{
	vrd_watched = &vrd_sides[side ? 1 : 0];
	memset(&vrd_log, 0, sizeof(vrd_log));
	entry(vrd_node(0));
	vrd_watched = NULL;
}

/* The originals, as the C reference runs them. */
vrd_entry_fn oracle_vrd_original_filters(void);
vrd_entry_fn oracle_vrd_original_filters(void)
{
	return oracle_obs_source_video_render_render_filters;
}

vrd_entry_fn oracle_vrd_original_main(void);
vrd_entry_fn oracle_vrd_original_main(void)
{
	return oracle_obs_source_video_render_main_render;
}

void oracle_vrd_log(struct oracle_vrd_log *out);
void oracle_vrd_log(struct oracle_vrd_log *out)
{
	*out = vrd_log;
}

size_t oracle_vrd_events(void);
size_t oracle_vrd_events(void)
{
	return VRD_EVENTS;
}

/* A side's references still held per node (0 when balanced), and its
 * linear sRGB flag. */
bool oracle_vrd_state(int side, int32_t *refs);
bool oracle_vrd_state(int side, int32_t *refs)
{
	const struct vrd_side *s = &vrd_sides[side ? 1 : 0];
	memcpy(refs, s->refs, sizeof(s->refs));
	return s->linear_srgb;
}

/* Whether the two sides' nodes and filter arrays are byte for byte the
 * same, their links compared by token. */
bool oracle_vrd_same(void);
bool oracle_vrd_same(void)
{
	const size_t size = sizeof(struct obs_source) * VRD_NODES;
	struct obs_source *x = bmemdup(vrd_sides[0].nodes, size);
	struct obs_source *y = bmemdup(vrd_sides[1].nodes, size);
	struct vrd_side *watched = vrd_watched;
	intptr_t fx[2], fy[2];
	for (int32_t i = 0; i < VRD_NODES; i++) {
		vrd_watched = &vrd_sides[0];
		x[i].filter_parent = (obs_source_t *)(intptr_t)vrd_token(x[i].filter_parent);
		x[i].filters.array = (obs_source_t **)(intptr_t)(x[i].filters.array != NULL);
		vrd_watched = &vrd_sides[1];
		y[i].filter_parent = (obs_source_t *)(intptr_t)vrd_token(y[i].filter_parent);
		y[i].filters.array = (obs_source_t **)(intptr_t)(y[i].filters.array != NULL);
	}
	for (int32_t i = 0; i < 2; i++) {
		vrd_watched = &vrd_sides[0];
		fx[i] = vrd_token(vrd_sides[0].filters[i]);
		vrd_watched = &vrd_sides[1];
		fy[i] = vrd_token(vrd_sides[1].filters[i]);
	}
	vrd_watched = watched;
	bool same = memcmp(x, y, size) == 0 && memcmp(fx, fy, sizeof(fx)) == 0;
	bfree(x);
	bfree(y);
	return same;
}
