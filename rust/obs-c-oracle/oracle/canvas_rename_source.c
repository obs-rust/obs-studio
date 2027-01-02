/* Tier 3 for obs_canvas_rename_source() (#6593): the original
 * (obs-canvas-rename-source.c.h, renamed oracle_*) and the production adapters
 * of obs-canvas-rename-source-fields.c.h over real struct obs_source and
 * struct obs_canvas layouts. The weak-canvas lookup, the canvas release, the
 * name-table rename and signal delivery are recording stand-ins, shared by
 * both sides, so every call and its payload are traced in order. */
/* The MSVC UCRT headers define snprintf and friends inline in every object
 * that includes them, which lets a COFF link pull this member into an
 * unrelated test; keep them declarations only. */
#define _NO_CRT_STDIO_INLINE
#include "obs-internal.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CRS_MUTATE_PAYLOAD 1u
#define CRS_MUTATE_FLAGS 2u
#define CRS_MUTATE_NAME 4u

struct crs_fixture {
	struct obs_source source;
	struct obs_canvas canvas;
	struct obs_core core;
	char trace[2048];
	size_t trace_len;
	char *taken;
	/* The name before the rename, kept as rename_cache keeps it. */
	char *replaced;
	bool has_canvas;
	/* The Rust renames in the canvas's registry (#7702). */
	bool registry;
	unsigned mutate;
	char source_signals;
	char canvas_signals;
	char core_signals;
};

static _Thread_local struct obs_core *crs_obs;
static _Thread_local struct crs_fixture *crs_current;

static obs_canvas_t *crs_get_canvas(obs_weak_canvas_t *weak);
static void crs_release(obs_canvas_t *canvas);
static void crs_setname_ht(struct obs_context_data *context, const char *name, void *phead,
			   struct obs_context_names *names);
static void crs_signal(signal_handler_t *handler, const char *signal, calldata_t *data);

void oracle_obs_canvas_rename_source(obs_source_t *source, const char *name);
#define obs_canvas_rules_global_signals oracle_obs_canvas_rules_global_signals
#include "obs-canvas-rules.h"
#define obs crs_obs
#define obs_weak_canvas_get_canvas crs_get_canvas
#define obs_source_get_canvas(source) crs_get_canvas((source)->canvas)
/* The source is in the canvas's list; Tier 1 and test_canvas_lifetimes cover
 * one that has left it (#7742). */
#define obs_canvas_registry_contains(registry, context) ((void)(context), (registry) != NULL)
#define obs_canvas_release crs_release
#define obs_context_data_setname_ht crs_setname_ht
#define signal_handler_signal crs_signal
#define obs_canvas_rename_source oracle_obs_canvas_rename_source
#include "canvas-rename-source.inc"
#undef obs_canvas_rename_source
/* The adapter calls back into Rust for the table; the bridge gets the same
 * recording stand-in there as the C (the real one is covered by the
 * context_setname tests). */
#define obs_canvas_rename_source_set crs_adapter_set
#include "canvas_rename_source_fields.inc"
#undef obs_canvas_rename_source_set
bool obs_canvas_rename_source_set(obs_source_t *source, const char *name, obs_canvas_t *canvas,
				  struct obs_context_names *names, obs_canvas_rename_source_setname_t setname);
bool obs_canvas_rename_source_set(obs_source_t *source, const char *name, obs_canvas_t *canvas,
				  struct obs_context_names *names, obs_canvas_rename_source_setname_t setname)
{
	(void)setname;
	crs_current->registry = true;
	return crs_adapter_set(source, name, canvas, names, crs_setname_ht);
}
#undef signal_handler_signal
#undef obs_context_data_setname_ht
#undef obs_canvas_release
#undef obs_canvas_registry_contains
#undef obs_source_get_canvas
#undef obs_weak_canvas_get_canvas
#undef obs
#undef obs_canvas_rules_global_signals

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static void crs_log(struct crs_fixture *f, const char *format, ...)
{
	va_list args;
	va_start(args, format);
	int n = vsnprintf(f->trace + f->trace_len, sizeof(f->trace) - f->trace_len, format, args);
	va_end(args);
	if (n < 0 || (size_t)n >= sizeof(f->trace) - f->trace_len)
		abort();
	f->trace_len += (size_t)n;
}

static const char *crs_or_null(const char *value)
{
	return value ? value : "(null)";
}

static obs_canvas_t *crs_get_canvas(obs_weak_canvas_t *weak)
{
	struct crs_fixture *f = crs_current;
	crs_log(f, "get_canvas weak=%s -> %s\n", weak == (void *)&f->canvas ? "ok" : "other",
		f->has_canvas ? "canvas" : "null");
	return f->has_canvas ? &f->canvas : NULL;
}

static void crs_release(obs_canvas_t *canvas)
{
	struct crs_fixture *f = crs_current;
	crs_log(f, "release %s\n", canvas == &f->canvas ? "ok" : "other");
}

static void crs_setname_ht(struct obs_context_data *context, const char *name, void *phead,
			   struct obs_context_names *names)
{
	struct crs_fixture *f = crs_current;
	crs_log(f, "setname_ht ctx=%s head=%s name=%s\n", context == &f->source.context ? "ok" : "other",
		phead == (f->registry ? (void *)&f->canvas.sources_registry : (void *)&f->canvas.sources) ? "ok"
													  : "other",
		crs_or_null(name));
	/* One occupied name resolves to a suffix, as the real setter does. */
	struct dstr resolved = {0};
	dstr_copy(&resolved, name);
	if (name && f->taken && strcmp(name, f->taken) == 0)
		dstr_cat(&resolved, " 2");
	bfree(f->replaced);
	f->replaced = context->name;
	context->name = resolved.array;
	names->prev_name = f->replaced;
	names->new_name = context->name;
}

static void crs_signal(signal_handler_t *handler, const char *signal, calldata_t *data)
{
	struct crs_fixture *f = crs_current;
	const char *who = handler == (void *)&f->source_signals   ? "source"
			  : handler == (void *)&f->canvas_signals ? "canvas"
			  : handler == (void *)&f->core_signals   ? "core"
								  : "other";
	const char *new_name = calldata_string(data, "new_name");
	const char *prev_name = calldata_string(data, "prev_name");
	crs_log(f, "signal %s %s source=%s new=%s prev=%s\n", who, signal,
		calldata_ptr(data, "source") == &f->source ? "ok" : "other", crs_or_null(new_name),
		crs_or_null(prev_name));

	if (handler == (void *)&f->source_signals) {
		if (f->mutate & CRS_MUTATE_PAYLOAD)
			calldata_set_string(data, "prev_name", "callback");
		if (f->mutate & CRS_MUTATE_NAME) {
			bfree(f->source.context.name);
			f->source.context.name = bstrdup("inside");
		}
	} else if (handler == (void *)&f->canvas_signals) {
		if (f->mutate & CRS_MUTATE_FLAGS)
			f->canvas.flags ^= MAIN;
	}
}

void *oracle_crs_new(const char *old_name, const char *taken, uint32_t flags, bool has_canvas, unsigned mutate);
void *oracle_crs_new(const char *old_name, const char *taken, uint32_t flags, bool has_canvas, unsigned mutate)
{
	struct crs_fixture *f = bzalloc(sizeof(*f));
	f->source.context.name = bstrdup(old_name);
	f->source.context.signals = (void *)&f->source_signals;
	f->source.canvas = (void *)&f->canvas;
	f->canvas.context.signals = (void *)&f->canvas_signals;
	f->canvas.flags = flags;
	pthread_mutex_init(&f->canvas.sources_mutex, NULL);
	f->core.signals = (void *)&f->core_signals;
	f->taken = bstrdup(taken);
	f->has_canvas = has_canvas;
	f->mutate = mutate;
	return f;
}

void oracle_crs_select(void *handle);
void oracle_crs_select(void *handle)
{
	struct crs_fixture *f = handle;
	crs_current = f;
	crs_obs = &f->core;
}

void *oracle_crs_source(void *handle);
void *oracle_crs_source(void *handle)
{
	struct crs_fixture *f = handle;
	return &f->source;
}

/* The trace so far, then the source's name and the canvas flags. */
const char *oracle_crs_trace(void *handle);
const char *oracle_crs_trace(void *handle)
{
	struct crs_fixture *f = handle;
	crs_log(f, "name=%s flags=%u\n", crs_or_null(f->source.context.name), (unsigned)f->canvas.flags);
	return f->trace;
}

void oracle_crs_free(void *handle);
void oracle_crs_free(void *handle)
{
	struct crs_fixture *f = handle;
	bfree(f->source.context.name);
	bfree(f->replaced);
	bfree(f->taken);
	pthread_mutex_destroy(&f->canvas.sources_mutex);
	bfree(f);
	crs_current = NULL;
	crs_obs = NULL;
}
