/* Test-only oracle: the original libobs/obs-view-api.c.h, unmodified, with
 * its functions renamed to oracle_* so it can link next to the Rust shims
 * (#1933). The hidden view accessors (obs-view.c) and the source calls it
 * makes are test doubles here that both sides call: each step goes to
 * oracle_view_trace's hook, so a C run and a Rust run give comparable
 * traces. Views are real struct obs_view (the doubles read and write its
 * fields as obs-view.c does; the lock only traces). Sources are
 * struct oracle_view_source, passed as obs_source_t pointers: a name for
 * the trace, a removed flag, and whether obs_source_get_ref() refuses it.
 *
 * obs_source_activate() and obs_source_deactivate() are obs-source's Rust
 * exports (#5811), which both sides reach. For a source no
 * oracle/source_activate.c fixture holds, their counter adapters are the
 * stand-ins there, which report each step here instead of touching the
 * source: the first step of a call (show_refs raised, or loaded) starts an
 * "activate" or "deactivate" event for AUX_VIEW, and a step on
 * activate_refs makes it MAIN_VIEW. The event is traced (call, source
 * name, view type) before the next traced step, when the hook changes, or
 * at oracle_view_flush(), so a trace reads as it did when these were
 * tracing doubles.
 *
 * obs_source_get_ref() and obs_source_release() are obs-source's Rust
 * exports too (#5818). For a source no oracle/source_refs.c fixture holds,
 * their control adapter is the stand-in there, which calls
 * oracle_view_ref_step() below: it traces "get_ref" or "release" with the
 * source's name, and the stand-in hands back a scratch control that refuses
 * a dying source and never reaches a destroy, so both behave as the doubles
 * that stood here did. A NULL source returns before any adapter, so neither
 * traces it any more, on either side.
 *
 * obs_source_video_render() is obs-source's Rust export as well (#5962):
 * its validity stand-in in oracle/source_video_render.c traces "render"
 * through oracle_view_render_step() below and stops the export there. */
#ifndef _WIN32
#define _GNU_SOURCE
#endif
/* Release libobs builds define NDEBUG, so obs_view_get_source() and
 * obs_view_set_source() return for an out-of-range channel instead of
 * asserting; the parity tests check that path. */
#ifndef NDEBUG
#define NDEBUG
#endif
#define obs_view_init oracle_obs_view_init
#define obs_view_create oracle_obs_view_create
#define obs_view_free oracle_obs_view_free
#define obs_view_destroy oracle_obs_view_destroy
#define obs_view_get_source oracle_obs_view_get_source
#define obs_view_set_source oracle_obs_view_set_source
#define obs_view_render oracle_obs_view_render
#define obs_view_add oracle_obs_view_add
#define obs_view_add2 oracle_obs_view_add2
#define obs_view_remove oracle_obs_view_remove
#define obs_view_enum_video_info oracle_obs_view_enum_video_info
/* The C reference's field accessors (#6149): the hybrid exports these names
 * from Rust over ViewState, so the oracle's own copies are renamed. */
#define obs_view_get_type oracle_obs_view_get_type
#define obs_view_set_type oracle_obs_view_set_type
#define obs_view_channel oracle_obs_view_channel
#define obs_view_set_channel oracle_obs_view_set_channel
#define obs_view_clear_channels oracle_obs_view_clear_channels

#include "obs-view-api.c.h"

#undef obs_view_init
#undef obs_view_create
#undef obs_view_free
#undef obs_view_destroy
#undef obs_view_get_source
#undef obs_view_set_source
#undef obs_view_render
#undef obs_view_add
#undef obs_view_add2
#undef obs_view_remove
#undef obs_view_enum_video_info
#undef obs_view_get_type
#undef obs_view_set_type
#undef obs_view_channel
#undef obs_view_set_channel
#undef obs_view_clear_channels

#include <stddef.h>
#include <stdint.h>
#include <string.h>

struct oracle_view_source {
	const char *name;
	bool removed;
	bool dying;
};

typedef void (*oracle_view_trace_fn)(const char *event, const char *name, long long value);

static oracle_view_trace_fn trace_hook;
static bool mutex_fails;
static struct obs_video_info *main_info;

#define ORACLE_VIEW_MIXES 16
static struct {
	struct obs_view *view;
	struct obs_video_info *ovi;
} mixes[ORACLE_VIEW_MIXES];
static size_t mix_num;

/* The activation event still open on this thread (see the top). */
static _Thread_local struct {
	bool open;
	bool deactivate;
	const obs_source_t *source;
	long long type;
} pending;

static void emit(const char *event, const char *name, long long value)
{
	if (trace_hook)
		trace_hook(event, name, value);
}

static const char *src_name(const obs_source_t *source);

void oracle_view_flush(void);
void oracle_view_flush(void)
{
	if (!pending.open)
		return;
	pending.open = false;
	emit(pending.deactivate ? "deactivate" : "activate", src_name(pending.source), pending.type);
}

static void trace(const char *event, const char *name, long long value)
{
	oracle_view_flush();
	emit(event, name, value);
}

/* One counter step of obs_source_activate() (deactivate false) or
 * obs_source_deactivate() (true) on a source: on activate_refs (active
 * true) or on show_refs. */
void oracle_view_activation_step(const obs_source_t *source, bool deactivate, bool active);
void oracle_view_activation_step(const obs_source_t *source, bool deactivate, bool active)
{
	if (active && pending.open && pending.deactivate == deactivate && pending.source == source) {
		pending.type = MAIN_VIEW;
		return;
	}
	oracle_view_flush();
	pending.open = true;
	pending.deactivate = deactivate;
	pending.source = source;
	pending.type = active ? MAIN_VIEW : AUX_VIEW;
}

static const char *src_name(const obs_source_t *source)
{
	return source ? ((const struct oracle_view_source *)(const void *)source)->name : NULL;
}

/* test controls */

void oracle_view_set_trace(oracle_view_trace_fn hook);
void oracle_view_reset(bool fail_mutex, struct obs_video_info *main_mix_info);
size_t oracle_view_mix_num(void);
struct obs_view *oracle_view_mix_at(size_t i);
obs_source_t *oracle_view_channel_at(struct obs_view *view, size_t channel);
int oracle_view_type_of(struct obs_view *view);
/* The detach-outputs fixture (oracle/view_detach_outputs.c) traces its lock
 * steps through the same hook and mirrors the mix list, so one trace holds
 * both sides' steps. */
void oracle_view_trace(const char *event, const char *name, long long value);
void oracle_vd_mix_reset(void);
void oracle_vd_mix_added(size_t i, struct obs_view *view, video_t *video);
void oracle_view_arm_mixes(struct obs_view *const *views, video_t *const *videos, size_t count);
void oracle_view_trace(const char *event, const char *name, long long value)
{
	trace(event, name, value);
}

/* The detach-outputs fixture's mix list, in the doubles' own array: the
 * Rust shim reads the view list here (obs_view_mix_count/_view) and each
 * mix's video through the fixture's spare, so both list the same mixes. */
void oracle_view_arm_mixes(struct obs_view *const *views, video_t *const *videos, size_t count)
{
	if (count > ORACLE_VIEW_MIXES)
		count = ORACLE_VIEW_MIXES;
	memset(mixes, 0, sizeof(mixes));
	oracle_vd_mix_reset();
	for (size_t i = 0; i < count; i++) {
		mixes[i].view = views[i];
		oracle_vd_mix_added(i, views[i], videos[i]);
	}
	mix_num = count;
}

void oracle_view_set_trace(oracle_view_trace_fn hook)
{
	oracle_view_flush();
	trace_hook = hook;
}

void oracle_view_reset(bool fail_mutex, struct obs_video_info *main_mix_info)
{
	mutex_fails = fail_mutex;
	main_info = main_mix_info;
	memset(mixes, 0, sizeof(mixes));
	mix_num = 0;
	oracle_vd_mix_reset();
}

size_t oracle_view_mix_num(void)
{
	return mix_num;
}

struct obs_view *oracle_view_mix_at(size_t i)
{
	return mixes[i].view;
}

obs_source_t *oracle_view_channel_at(struct obs_view *view, size_t channel)
{
	return view->channels[channel];
}

int oracle_view_type_of(struct obs_view *view)
{
	return (int)view->type;
}

/* The slot in struct obs_view that holds the Rust-owned state. The hybrid's
 * shared obs-view.c helper is the real one; here it lets the Rust shims find
 * the state they allocate. */
void **obs_view_state_ref(struct obs_view *view);
void **obs_view_state_ref(struct obs_view *view)
{
	return &view->state;
}

/* The real struct obs_view's layout, for the Rust layout test. */
size_t oracle_view_layout(size_t index);
size_t oracle_view_layout(size_t index)
{
	const size_t layout[] = {
		sizeof(struct obs_view),
		_Alignof(struct obs_view),
		offsetof(struct obs_view, channels_mutex),
		offsetof(struct obs_view, channels),
		offsetof(struct obs_view, type),
		offsetof(struct obs_view, state),
		sizeof(pthread_mutex_t),
	};
	return index < sizeof(layout) / sizeof(layout[0]) ? layout[index] : SIZE_MAX;
}

/* obs-view.c accessors */

size_t obs_view_struct_size(void)
{
	return sizeof(struct obs_view);
}

bool obs_view_mutex_init(struct obs_view *view)
{
	trace("mutex_init", NULL, 0);
	(void)view;
	return !mutex_fails;
}

void obs_view_mutex_destroy(struct obs_view *view)
{
	(void)view;
	trace("mutex_destroy", NULL, 0);
}

void obs_view_lock(struct obs_view *view)
{
	(void)view;
	trace("lock", NULL, 0);
}

void obs_view_unlock(struct obs_view *view)
{
	(void)view;
	trace("unlock", NULL, 0);
}

/* The C reference's field accessors. The channel/type/clear steps are no
 * longer traced: the hybrid keeps the same values in ViewState and reaches
 * them without these calls, so tracing them on one side only would compare
 * test instrumentation instead of behavior (the parity harness compares the
 * resulting channel table and type after every step). */
enum view_type oracle_obs_view_get_type(const struct obs_view *view)
{
	return view->type;
}

void oracle_obs_view_set_type(struct obs_view *view, enum view_type type)
{
	view->type = type;
}

obs_source_t *oracle_obs_view_channel(const struct obs_view *view, size_t channel)
{
	return view->channels[channel];
}

void oracle_obs_view_set_channel(struct obs_view *view, size_t channel, obs_source_t *source)
{
	view->channels[channel] = source;
}

void oracle_obs_view_clear_channels(struct obs_view *view)
{
	memset(view->channels, 0, sizeof(view->channels));
}

/* struct obs_view's legacy fields' compatibility mirror (#6149). The real
 * helpers are libobs/obs-view-mirror.c.h, shared by the hybrid and the C
 * reference; these are the same one-field steps, so a Rust shim driven through
 * the oracle touches the real struct exactly as it does in libobs: it writes
 * both stores, and a view with no Rust state reads the legacy fields. */
enum view_type obs_view_mirror_type(const struct obs_view *view)
{
	return view->type;
}

void obs_view_mirror_set_type(struct obs_view *view, enum view_type type)
{
	view->type = type;
}

obs_source_t *obs_view_mirror_channel(const struct obs_view *view, size_t channel)
{
	return view->channels[channel];
}

void obs_view_mirror_set_channel(struct obs_view *view, size_t channel, obs_source_t *source)
{
	view->channels[channel] = source;
}

void obs_view_mirror_clear_channels(struct obs_view *view)
{
	memset(view->channels, 0, sizeof(view->channels));
}

bool obs_view_source_removed(const obs_source_t *source)
{
	return ((const struct oracle_view_source *)(const void *)source)->removed;
}

struct obs_video_info *obs_view_main_mix_info(void)
{
	return main_info;
}

video_t *obs_view_mix_add(struct obs_view *view, struct obs_video_info *ovi)
{
	trace("mix_add", NULL, (long long)mix_num);
	if (mix_num == ORACLE_VIEW_MIXES)
		return NULL;
	mixes[mix_num].view = view;
	mixes[mix_num].ovi = ovi;
	oracle_vd_mix_added(mix_num, view, (video_t *)(uintptr_t)(0x9000 + mix_num + 1));
	mix_num++;
	return (video_t *)(uintptr_t)(0x9000 + mix_num);
}

void obs_view_mixes_lock(void)
{
	trace("mixes_lock", NULL, 0);
}

void obs_view_mixes_unlock(void)
{
	trace("mixes_unlock", NULL, 0);
}

size_t obs_view_mix_count(void)
{
	return mix_num;
}

struct obs_view *obs_view_mix_view(size_t i)
{
	return mixes[i].view;
}

void obs_view_mix_clear_view(size_t i)
{
	trace("mix_clear", NULL, (long long)i);
	mixes[i].view = NULL;
}

struct obs_video_info *obs_view_mix_info(size_t i)
{
	return mixes[i].ovi;
}

/* obs-source.c calls */

/* One obs_source_get_ref() or obs_source_release() of a non-NULL source,
 * reached from oracle/source_refs.c's control stand-in (see the top): traces
 * it and answers whether the source is being destroyed. */
bool oracle_view_ref_step(const obs_source_t *source, bool release);
bool oracle_view_ref_step(const obs_source_t *source, bool release)
{
	trace(release ? "release" : "get_ref", src_name(source), 0);
	return ((const struct oracle_view_source *)(const void *)source)->dying;
}

/* One obs_source_video_render() of a source, which is obs-source's Rust
 * export too (#5962). For a source no oracle/source_video_render.c fixture
 * holds, its validity adapter is the stand-in there, which calls this: it
 * traces "render" with the source's name, and the stand-in fails the check
 * so the export reads nothing of the source, as the double that stood here
 * did. */
void oracle_view_render_step(const obs_source_t *source);
void oracle_view_render_step(const obs_source_t *source)
{
	trace("render", src_name(source), 0);
}
