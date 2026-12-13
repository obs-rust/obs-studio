/* Tier 3: the unchanged extracted obs_source_video_tick()
 * (libobs/obs-source-video-tick-entry.c.h), renamed
 * oracle_obs_source_video_tick, against the Rust export, over the real
 * source layout. The decisions it asks are the oracle's original C
 * (source_video_tick.c).
 *
 * The production adapters the Rust export calls
 * (libobs/obs-source-video-tick-entry-fields.c.h) are compiled here under
 * their real names, the one definition of each in the test binaries. Both
 * they and the original go through the same stand-ins: the validity check,
 * obs_transition_tick(), async_tick(), process_media_actions(),
 * obs_source_deferred_update(), gs_texrender_reset(), the show, hide,
 * activate and deactivate steps and the plugin's video_tick log one event
 * each, with the field the step is about at that moment, and so do the
 * filter lock, each filter reference taken and each release (#6497). With
 * the clobber
 * bits set they also rewrite fields as they go, so a field read or written
 * in another place than the C's shows. The log is per thread.
 *
 * Each side of a case (0 the C, 1 the Rust) has its own source and filters,
 * so the two can be compared byte for byte afterwards. */
#define _NO_CRT_STDIO_INLINE
#include <stddef.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define VTE_FILTERS 6
#define VTE_EVENTS 256

enum vte_kind {
	VTE_VALID = 1,
	VTE_TRANSITION,
	VTE_ASYNC,
	VTE_MEDIA,
	VTE_DEFERRED,
	VTE_TEXRENDER,
	VTE_SHOW,
	VTE_HIDE,
	VTE_ACTIVATE,
	VTE_DEACTIVATE,
	VTE_PLUGIN_TICK,
	VTE_LOCK_FILTERS,
	VTE_UNLOCK_FILTERS,
	VTE_GET_REF,
	VTE_RELEASE,
};

struct oracle_vte_event {
	uint32_t kind;
	int32_t token;
	int64_t a;
	int64_t b;
};

struct oracle_vte_log {
	uint32_t events;
	struct oracle_vte_event event[VTE_EVENTS];
};

/* A case: the source's fields, its filter count, and the stand-ins'
 * clobbers. Mirrored by the parity test. */
struct oracle_vte_spec {
	int64_t defer;
	int64_t show_refs;
	int64_t activate_refs;
	int32_t type;
	uint32_t flags;
	/* the output flags async_tick() leaves with clobber bit 0 */
	uint32_t clob_flags;
	uint32_t filters;
	/* bit 0: async_tick() stores clob_flags in info.output_flags; bit 1:
	 * the source's show and hide steps flip activate_refs between 0 and 1;
	 * bit 2: the source's own show, hide, activate and deactivate steps
	 * drop the last filter; bit 3: the deferred update flips
	 * filter_texrender between NULL and set; bit 4: the plugin's video_tick
	 * sets async_rendered and deinterlace_rendered; bit 5: the source's
	 * activate and deactivate steps clear context.data; bit 6: the media
	 * actions set defer_update_count to 1 and the transition tick sets
	 * show_refs to 1; bit 7: every step flips the flag it is about (showing
	 * or active) on the source it runs on */
	uint32_t clobber;
	/* bit k: filter k's last reference is gone (obs_source_get_ref() gives
	 * NULL) */
	uint32_t gone;
	bool showing;
	bool active;
	bool texrender;
	bool data;
	bool video_tick;
	bool async_rendered;
	bool deinterlace_rendered;
	bool null_source;
};

struct vte_side {
	struct obs_source *source;
	struct obs_source *filters[VTE_FILTERS];
};

/* The data every case's source carries, the same on both sides. */
static int vte_data;
/* A texrender that is never dereferenced: the reset is a stand-in. */
static char vte_texrender_object;
#define VTE_TEXRENDER_PTR ((gs_texrender_t *)(void *)&vte_texrender_object)

static THREAD_LOCAL struct vte_side vte_sides[2];
static THREAD_LOCAL struct oracle_vte_spec vte_spec;
static THREAD_LOCAL struct oracle_vte_log vte_log;
static THREAD_LOCAL struct vte_side *vte_watched;

static void vte_record(uint32_t kind, int32_t token, int64_t a, int64_t b)
{
	if (vte_log.events >= VTE_EVENTS)
		return;
	struct oracle_vte_event *e = &vte_log.event[vte_log.events++];
	e->kind = kind;
	e->token = token;
	e->a = a;
	e->b = b;
}

/* 0 the source, k + 1 its filter k, -1 NULL, VTE_FILTERS + 1 unknown. */
static int32_t vte_token(const void *source)
{
	if (!source)
		return -1;
	for (int s = 0; s < 2; s++) {
		const struct vte_side *side = &vte_sides[s];
		if (source == side->source)
			return 0;
		for (int32_t i = 0; i < VTE_FILTERS; i++)
			if (source == side->filters[i])
				return i + 1;
	}
	return VTE_FILTERS + 1;
}

static bool vte_is_source(const obs_source_t *source)
{
	return vte_watched && source == vte_watched->source;
}

static bool vte_valid(const void *obj, const char *func)
{
	vte_record(VTE_VALID, vte_token(obj), obj != NULL, strcmp(func, "obs_source_video_tick") == 0);
	return obj != NULL;
}

static void vte_transition_tick(obs_source_t *source, float seconds)
{
	double s = (double)seconds;
	int64_t bits;
	memcpy(&bits, &s, sizeof(bits));
	vte_record(VTE_TRANSITION, vte_token(source), bits, 0);
	if (vte_spec.clobber & 64)
		os_atomic_set_long(&source->show_refs, 1);
}

static void vte_async_tick(obs_source_t *source)
{
	vte_record(VTE_ASYNC, vte_token(source), source->info.output_flags, 0);
	if (vte_spec.clobber & 1)
		source->info.output_flags = vte_spec.clob_flags;
}

static void vte_media(obs_source_t *source)
{
	vte_record(VTE_MEDIA, vte_token(source), source->info.output_flags, 0);
	if (vte_spec.clobber & 64)
		os_atomic_set_long(&source->defer_update_count, 1);
}

static void vte_deferred(obs_source_t *source)
{
	vte_record(VTE_DEFERRED, vte_token(source), os_atomic_load_long(&source->defer_update_count), 0);
	if (vte_spec.clobber & 8)
		source->filter_texrender = source->filter_texrender ? NULL : VTE_TEXRENDER_PTR;
}

static void vte_texrender_reset(gs_texrender_t *texrender)
{
	vte_record(VTE_TEXRENDER, 0, texrender == VTE_TEXRENDER_PTR ? 1 : texrender ? 2 : 0, 0);
}

/* What every step does: the event, with the source's showing and active
 * flags and its filter count, then the clobbers. */
static void vte_step(uint32_t kind, obs_source_t *source)
{
	const bool show_step = kind == VTE_SHOW || kind == VTE_HIDE;
	vte_record(kind, vte_token(source), (int64_t)source->showing | ((int64_t)source->active << 1),
		   (int64_t)source->filters.num);
	if ((vte_spec.clobber & 128)) {
		if (show_step)
			source->showing = !source->showing;
		else
			source->active = !source->active;
	}
	if (!vte_is_source(source))
		return;
	if ((vte_spec.clobber & 2) && show_step)
		os_atomic_set_long(&source->activate_refs, os_atomic_load_long(&source->activate_refs) ? 0 : 1);
	if ((vte_spec.clobber & 4) && source->filters.num)
		source->filters.num--;
	if ((vte_spec.clobber & 32) && !show_step)
		source->context.data = NULL;
}

static void vte_show(obs_source_t *source)
{
	vte_step(VTE_SHOW, source);
}

static void vte_hide(obs_source_t *source)
{
	vte_step(VTE_HIDE, source);
}

static void vte_activate(obs_source_t *source)
{
	vte_step(VTE_ACTIVATE, source);
}

static void vte_deactivate(obs_source_t *source)
{
	vte_step(VTE_DEACTIVATE, source);
}

static void vte_plugin_tick(void *data, float seconds)
{
	double s = (double)seconds;
	int64_t bits;
	memcpy(&bits, &s, sizeof(bits));
	obs_source_t *source = vte_watched ? vte_watched->source : NULL;
	vte_record(VTE_PLUGIN_TICK, data == &vte_data ? 0 : -1, bits,
		   source ? (int64_t)source->async_rendered | ((int64_t)source->deinterlace_rendered << 1) : -1);
	if (source && (vte_spec.clobber & 16)) {
		source->async_rendered = true;
		source->deinterlace_rendered = true;
	}
}

/* The filter walk's lock, references and releases (#6497). The lock is
 * the source's filter_mutex, logged with the source it belongs to; the
 * mutex itself is never touched (the fixture's is zeroed). */
static void vte_lock(pthread_mutex_t *mutex)
{
	const struct obs_source *source =
		(const struct obs_source *)(const void *)((const char *)mutex -
							  offsetof(struct obs_source, filter_mutex));
	vte_record(VTE_LOCK_FILTERS, vte_token(source), (int64_t)source->filters.num, 0);
}

static void vte_unlock(pthread_mutex_t *mutex)
{
	const struct obs_source *source =
		(const struct obs_source *)(const void *)((const char *)mutex -
							  offsetof(struct obs_source, filter_mutex));
	vte_record(VTE_UNLOCK_FILTERS, vte_token(source), (int64_t)source->filters.num, 0);
}

static obs_source_t *vte_get_ref(obs_source_t *filter)
{
	int32_t token = vte_token(filter);
	bool gone = token >= 1 && token <= VTE_FILTERS && (vte_spec.gone & (1u << (token - 1)));
	vte_record(VTE_GET_REF, token, gone, 0);
	return gone ? NULL : filter;
}

static void vte_release(obs_source_t *filter)
{
	vte_record(VTE_RELEASE, vte_token(filter), 0, 0);
}

/* The edge keeps its enum's own tag here: source_video_tick.c defines the
 * same values under the renamed tag, so only the call is renamed (a
 * function-like macro leaves `enum obs_source_video_tick_edge` alone). */
bool oracle_obs_source_video_tick_transition(int type);
bool oracle_obs_source_video_tick_async(uint32_t output_flags);
bool oracle_obs_source_video_tick_media(uint32_t output_flags);
bool oracle_obs_source_video_tick_deferred_update(long defer_update_count);
enum obs_source_video_tick_edge oracle_obs_source_video_tick_edge(long refs, bool was);
bool oracle_obs_source_video_tick_calls_tick(bool has_data, bool has_callback);
void oracle_obs_source_video_tick(obs_source_t *source, float seconds);

#pragma push_macro("obs_source_valid")
#undef obs_source_valid
#define obs_source_valid(ptr, func) vte_valid(ptr, func)
#define obs_transition_tick vte_transition_tick
#define async_tick vte_async_tick
#define process_media_actions vte_media
#define obs_source_deferred_update vte_deferred
#define gs_texrender_reset vte_texrender_reset
#define show_source vte_show
#define hide_source vte_hide
#define activate_source vte_activate
#define deactivate_source vte_deactivate
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock vte_lock
#define pthread_mutex_unlock vte_unlock
#define obs_source_get_ref vte_get_ref
#define obs_source_release vte_release

#define obs_source_video_tick oracle_obs_source_video_tick
#define obs_source_video_tick_transition oracle_obs_source_video_tick_transition
#define obs_source_video_tick_async oracle_obs_source_video_tick_async
#define obs_source_video_tick_media oracle_obs_source_video_tick_media
#define obs_source_video_tick_deferred_update oracle_obs_source_video_tick_deferred_update
#define obs_source_video_tick_edge(refs, was) oracle_obs_source_video_tick_edge(refs, was)
#define obs_source_video_tick_calls_tick oracle_obs_source_video_tick_calls_tick

#include "source-video-tick-entry.inc"

#undef obs_source_video_tick_calls_tick
#undef obs_source_video_tick_edge
#undef obs_source_video_tick_deferred_update
#undef obs_source_video_tick_media
#undef obs_source_video_tick_async
#undef obs_source_video_tick_transition
#undef obs_source_video_tick

#include "source-video-tick-entry-fields.inc"

#undef obs_source_release
#undef obs_source_get_ref
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
#undef deactivate_source
#undef activate_source
#undef hide_source
#undef show_source
#undef gs_texrender_reset
#undef obs_source_deferred_update
#undef process_media_actions
#undef async_tick
#undef obs_transition_tick
#undef obs_source_valid
#pragma pop_macro("obs_source_valid")

/* ------------------------------------------------------------------------ */
/* the fixtures */

static struct obs_source *vte_new_source(int32_t type, uint32_t flags)
{
	struct obs_source *source = bzalloc(sizeof(struct obs_source));
	source->info.type = (enum obs_source_type)type;
	source->info.output_flags = flags;
	return source;
}

/* Side `side`'s source and filters, set to `spec` (which also becomes the
 * stand-ins' script). */
struct obs_source *oracle_vte_new(const struct oracle_vte_spec *spec, int side);
struct obs_source *oracle_vte_new(const struct oracle_vte_spec *spec, int side)
{
	struct vte_side *s = &vte_sides[side ? 1 : 0];
	vte_spec = *spec;
	struct obs_source *source = vte_new_source(spec->type, spec->flags);
	s->source = source;
	source->defer_update_count = (long)spec->defer;
	source->show_refs = (long)spec->show_refs;
	source->activate_refs = (long)spec->activate_refs;
	source->showing = spec->showing;
	source->active = spec->active;
	source->filter_texrender = spec->texrender ? VTE_TEXRENDER_PTR : NULL;
	source->context.data = spec->data ? &vte_data : NULL;
	source->info.video_tick = spec->video_tick ? vte_plugin_tick : NULL;
	source->async_rendered = spec->async_rendered;
	source->deinterlace_rendered = spec->deinterlace_rendered;
	for (uint32_t i = 0; i < spec->filters && i < VTE_FILTERS; i++) {
		struct obs_source *filter = vte_new_source(OBS_SOURCE_TYPE_FILTER, OBS_SOURCE_VIDEO);
		s->filters[i] = filter;
		da_push_back(source->filters, &filter);
	}
	return source;
}

void oracle_vte_free(int side);
void oracle_vte_free(int side)
{
	struct vte_side *s = &vte_sides[side ? 1 : 0];
	if (!s->source)
		return;
	if (vte_watched == s)
		vte_watched = NULL;
	da_free(s->source->filters);
	bfree(s->source);
	s->source = NULL;
	for (size_t i = 0; i < VTE_FILTERS; i++) {
		bfree(s->filters[i]);
		s->filters[i] = NULL;
	}
}

/* Watch side `side` on this thread and clear the log. */
void oracle_vte_watch(int side);
void oracle_vte_watch(int side)
{
	vte_watched = &vte_sides[side ? 1 : 0];
	memset(&vte_log, 0, sizeof(vte_log));
}

void oracle_vte_log(struct oracle_vte_log *out);
void oracle_vte_log(struct oracle_vte_log *out)
{
	*out = vte_log;
}

/* What a side's source holds afterwards. */
struct oracle_vte_result {
	int64_t defer;
	int64_t show_refs;
	int64_t activate_refs;
	uint32_t flags;
	uint32_t filters;
	int32_t texrender;
	bool showing;
	bool active;
	bool data;
	bool async_rendered;
	bool deinterlace_rendered;
	bool filter_showing[VTE_FILTERS];
	bool filter_active[VTE_FILTERS];
};

void oracle_vte_result(int side, struct oracle_vte_result *out);
void oracle_vte_result(int side, struct oracle_vte_result *out)
{
	const struct vte_side *s = &vte_sides[side ? 1 : 0];
	const struct obs_source *source = s->source;

	memset(out, 0, sizeof(*out));
	out->defer = source->defer_update_count;
	out->show_refs = source->show_refs;
	out->activate_refs = source->activate_refs;
	out->flags = source->info.output_flags;
	out->filters = (uint32_t)source->filters.num;
	out->texrender = source->filter_texrender == VTE_TEXRENDER_PTR ? 1 : source->filter_texrender ? 2 : 0;
	out->showing = source->showing;
	out->active = source->active;
	out->data = source->context.data != NULL;
	out->async_rendered = source->async_rendered;
	out->deinterlace_rendered = source->deinterlace_rendered;
	for (size_t i = 0; i < VTE_FILTERS; i++) {
		if (s->filters[i]) {
			out->filter_showing[i] = s->filters[i]->showing;
			out->filter_active[i] = s->filters[i]->active;
		}
	}
}

/* Whether the two sides' sources and filters are byte for byte the same
 * outside their own allocations: the filter array is taken from side 0
 * (the parity test compares the filters by token). */
bool oracle_vte_same(void);
bool oracle_vte_same(void)
{
	struct obs_source *x = bmemdup(vte_sides[0].source, sizeof(struct obs_source));
	struct obs_source *y = bmemdup(vte_sides[1].source, sizeof(struct obs_source));
	y->filters.array = x->filters.array;
	bool same = memcmp(x, y, sizeof(*x)) == 0;
	for (size_t i = 0; same && i < VTE_FILTERS; i++) {
		const struct obs_source *fx = vte_sides[0].filters[i];
		const struct obs_source *fy = vte_sides[1].filters[i];
		if (!fx || !fy)
			same = fx == fy;
		else
			same = memcmp(fx, fy, sizeof(*fx)) == 0;
	}
	bfree(x);
	bfree(y);
	return same;
}

size_t oracle_vte_filters(void);
size_t oracle_vte_filters(void)
{
	return VTE_FILTERS;
}

/* The original, as the C reference runs it, on side 0 (NULL when the spec
 * says so). */
void oracle_vte_run(float seconds);
void oracle_vte_run(float seconds)
{
	oracle_obs_source_video_tick(vte_spec.null_source ? NULL : vte_sides[0].source, seconds);
}
