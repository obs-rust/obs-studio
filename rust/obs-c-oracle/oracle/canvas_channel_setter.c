/* Tier 3 for obs_canvas_set_channel() (#7080): the original
 * (libobs/obs-canvas-channel-setter.c.h, renamed oracle_*) and the production
 * adapters of libobs/obs-canvas-channel-setter-fields.c.h over real
 * struct obs_canvas, struct obs_view and struct obs_source layouts. The view
 * lock and channel table, the source references and activation, and signal
 * delivery are recording stand-ins shared by both sides, so every call and
 * its payload are traced in order. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
/* Release libobs builds define NDEBUG, so the setter's channel assert is not
 * there and its rule check refuses an out-of-range channel instead; the
 * parity tests check that path. */
#ifndef NDEBUG
#define NDEBUG
#endif
#include "obs-internal.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* The local signal replaces the payload's source; the global signal, which
 * the original reaches only after reading canvas->flags again, flips the
 * flags. */
#define CCS_MUTATE_PAYLOAD 1u
#define CCS_MUTATE_FLAGS 2u
#define CCS_REFUSE 1u

struct ccs_fixture {
	struct obs_canvas canvas;
	struct obs_core core;
	struct obs_source first;
	struct obs_source second;
	struct obs_source third;
	/* Marker fields, never handler objects: the handler pointers are these
	 * fixture addresses cast, so local and global stay distinguishable even
	 * though both signals are named "channel_change". */
	char local_signals;
	char core_signals;
	char trace[4096];
	size_t trace_len;
	unsigned mutate;
	unsigned refuse;
};

static _Thread_local struct obs_core *ccs_obs;
static _Thread_local struct ccs_fixture *ccs_current;

static void ccs_lock(struct obs_view *view);
static void ccs_unlock(struct obs_view *view);
static obs_source_t *ccs_get_ref(obs_source_t *source);
static void ccs_release(obs_source_t *source);
static obs_source_t *ccs_channel(const struct obs_view *view, size_t channel);
static void ccs_set_channel(struct obs_view *view, size_t channel, obs_source_t *source);
static enum view_type ccs_get_type(const struct obs_view *view);
static void ccs_activate(obs_source_t *source, enum view_type type);
static void ccs_deactivate(obs_source_t *source, enum view_type type);
static void ccs_signal(signal_handler_t *handler, const char *signal, calldata_t *data);

void oracle_obs_canvas_set_channel(obs_canvas_t *canvas, uint32_t channel, obs_source_t *source);
bool oracle_obs_canvas_rules_channel_ok(uint32_t channel);
bool oracle_obs_canvas_rules_global_signals(uint32_t flags);
#define obs_canvas_rules_channel_ok oracle_obs_canvas_rules_channel_ok
#define obs_canvas_rules_global_signals oracle_obs_canvas_rules_global_signals
#include "obs-canvas-rules.h"
#define obs ccs_obs
#define obs_view_lock ccs_lock
#define obs_view_unlock ccs_unlock
#define obs_source_get_ref ccs_get_ref
#define obs_source_release ccs_release
#define obs_view_channel ccs_channel
#define obs_view_set_channel ccs_set_channel
#define obs_view_get_type ccs_get_type
#define obs_source_activate ccs_activate
#define obs_source_deactivate ccs_deactivate
#define signal_handler_signal ccs_signal
#define obs_canvas_set_channel oracle_obs_canvas_set_channel
#include "canvas-channel-setter.inc"
#undef obs_canvas_set_channel
#include "canvas_channel_setter_fields.inc"
#undef signal_handler_signal
#undef obs_source_deactivate
#undef obs_source_activate
#undef obs_view_get_type
#undef obs_view_set_channel
#undef obs_view_channel
#undef obs_source_release
#undef obs_source_get_ref
#undef obs_view_unlock
#undef obs_view_lock
#undef obs
#undef obs_canvas_rules_global_signals
#undef obs_canvas_rules_channel_ok

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static void ccs_log(struct ccs_fixture *f, const char *format, ...)
{
	va_list args;
	va_start(args, format);
	int n = vsnprintf(f->trace + f->trace_len, sizeof(f->trace) - f->trace_len, format, args);
	va_end(args);
	if (n < 0 || (size_t)n >= sizeof(f->trace) - f->trace_len)
		abort();
	f->trace_len += (size_t)n;
}

static const char *ccs_src_name(struct ccs_fixture *f, const obs_source_t *source)
{
	if (source == NULL)
		return "null";
	if (source == &f->first)
		return "first";
	if (source == &f->second)
		return "second";
	if (source == &f->third)
		return "third";
	return "other";
}

static void ccs_lock(struct obs_view *view)
{
	struct ccs_fixture *f = ccs_current;
	ccs_log(f, "lock %s\n", view == &f->canvas.view ? "ok" : "other");
}

static void ccs_unlock(struct obs_view *view)
{
	struct ccs_fixture *f = ccs_current;
	ccs_log(f, "unlock %s\n", view == &f->canvas.view ? "ok" : "other");
}

static obs_source_t *ccs_get_ref(obs_source_t *source)
{
	struct ccs_fixture *f = ccs_current;
	obs_source_t *value = (f->refuse & CCS_REFUSE) ? NULL : source;
	ccs_log(f, "get_ref %s refuse=%u -> %s\n", ccs_src_name(f, source), f->refuse, ccs_src_name(f, value));
	return value;
}

static void ccs_release(obs_source_t *source)
{
	struct ccs_fixture *f = ccs_current;
	/* As obs_source_release(NULL): a no-op in the library. */
	if (source == NULL)
		return;
	ccs_log(f, "release %s\n", ccs_src_name(f, source));
}

static obs_source_t *ccs_channel(const struct obs_view *view, size_t channel)
{
	struct ccs_fixture *f = ccs_current;
	obs_source_t *value = view->channels[channel];
	ccs_log(f, "channel %llu -> %s\n", (unsigned long long)channel, ccs_src_name(f, value));
	return value;
}

static void ccs_set_channel(struct obs_view *view, size_t channel, obs_source_t *source)
{
	struct ccs_fixture *f = ccs_current;
	view->channels[channel] = source;
	ccs_log(f, "set_channel %llu source=%s\n", (unsigned long long)channel, ccs_src_name(f, source));
}

static enum view_type ccs_get_type(const struct obs_view *view)
{
	struct ccs_fixture *f = ccs_current;
	ccs_log(f, "get_type %llu\n", (unsigned long long)view->type);
	return view->type;
}

static void ccs_activate(obs_source_t *source, enum view_type type)
{
	struct ccs_fixture *f = ccs_current;
	ccs_log(f, "activate %s type=%llu\n", ccs_src_name(f, source), (unsigned long long)type);
}

static void ccs_deactivate(obs_source_t *source, enum view_type type)
{
	struct ccs_fixture *f = ccs_current;
	ccs_log(f, "deactivate %s type=%llu\n", ccs_src_name(f, source), (unsigned long long)type);
}

static void ccs_signal(signal_handler_t *handler, const char *signal, calldata_t *data)
{
	struct ccs_fixture *f = ccs_current;
	const char *who = handler == (void *)&f->local_signals            ? "local"
			  : handler == f->core.signals                    ? "core"
			  : handler == (void *)&f->canvas.context.signals ? "canvas"
									  : "other";
	const char *canvas_ok = calldata_ptr(data, "canvas") == (void *)&f->canvas ? "ok" : "other";
	ccs_log(f, "signal %s %s canvas=%s channel=%lld prev=%s source=%s\n", who, signal, canvas_ok,
		(long long)calldata_int(data, "channel"), ccs_src_name(f, calldata_ptr(data, "prev_source")),
		ccs_src_name(f, calldata_ptr(data, "source")));
	if (handler == (void *)&f->local_signals) {
		if (f->mutate & CCS_MUTATE_PAYLOAD)
			calldata_set_ptr(data, "source", (void *)&f->third);
	} else if (handler == f->core.signals) {
		/* The core handler is the callback the original reaches only after
		 * reading the flags, so this runs after that read. */
		if (f->mutate & CCS_MUTATE_FLAGS)
			f->canvas.flags ^= (uint32_t)1u;
	}
}
void *oracle_ccs_new(uint32_t flags, unsigned view_type, unsigned prev_selector, unsigned mutate, unsigned refuse);
void *oracle_ccs_new(uint32_t flags, unsigned view_type, unsigned prev_selector, unsigned mutate, unsigned refuse)
{
	struct ccs_fixture *f = bzalloc(sizeof(*f));
	f->canvas.context.signals = (void *)&f->local_signals;
	f->canvas.flags = flags;
	f->canvas.view.type = (enum view_type)view_type;
	f->core.signals = (void *)&f->core_signals;
	f->mutate = mutate;
	f->refuse = refuse;
	/* A real view: the channel table starts null, except the one the case
	 * installs as the previous source. */
	if (prev_selector != 0) {
		obs_source_t *prev = prev_selector == 1 ? &f->first : &f->second;
		f->canvas.view.channels[2] = prev;
		f->canvas.view.channels[5] = prev;
	}
	return f;
}

void oracle_ccs_select(void *handle);
void oracle_ccs_select(void *handle)
{
	struct ccs_fixture *f = handle;
	ccs_current = f;
	ccs_obs = &f->core;
}

void *oracle_ccs_canvas(void *handle);
void *oracle_ccs_canvas(void *handle)
{
	struct ccs_fixture *f = handle;
	return &f->canvas;
}

void *oracle_ccs_source(void *handle, unsigned selector);
void *oracle_ccs_source(void *handle, unsigned selector)
{
	struct ccs_fixture *f = handle;
	if (selector == 1)
		return &f->first;
	if (selector == 2)
		return &f->second;
	if (selector == 3)
		return &f->third;
	return NULL;
}

const char *oracle_ccs_trace(void *handle);
const char *oracle_ccs_trace(void *handle)
{
	struct ccs_fixture *f = handle;
	ccs_log(f, "flags=%llu channel2=%s channel5=%s\n", (unsigned long long)f->canvas.flags,
		ccs_src_name(f, f->canvas.view.channels[2]), ccs_src_name(f, f->canvas.view.channels[5]));
	return f->trace;
}

void oracle_ccs_free(void *handle);
void oracle_ccs_free(void *handle)
{
	struct ccs_fixture *f = handle;
	bfree(f);
	ccs_current = NULL;
	ccs_obs = NULL;
}
