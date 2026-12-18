/* Original context setup trio (#6406) and the real-header adapters of
 * obs-context-setup-fields.c.h on one recording fixture. Under cargo test
 * these adapters are the only definitions of their real names, so the Rust
 * shims reach this fixture.
 *
 * The fixture holds a pool of real struct obs_context_data. Every call the
 * trio makes outside the context goes to a recorder that appends to the
 * trace: the mutex init (which can be made to fail) and destroy, the signal
 * and proc handler create (which can be made to fail) and destroy, the UUID
 * generator, dup_name(), obs_data_newref() and obs_data_release(), the hotkey
 * release, the list removal and bfree() of a name or UUID. Handlers,
 * settings and objects are fixture addresses, traced by label; strings are
 * traced by content.
 *
 * Each step runs one init (with a chosen type, private flag, settings,
 * hotkey data, name, UUID and failing step), free, control init, or puts a
 * name in a context's rename cache (as a rename does), then appends every
 * context: type, private flag, handlers, UUID, name, settings, hotkey data,
 * rename-cache size, control object and destroy callback. The probe runs a
 * case with the original or with candidates and returns the trace, so two
 * runs compare as strings.
 *
 * A step the callers never make (an init of a context already set up, a
 * control init of a context that has one) is skipped and marked, the same
 * way for both runs. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CX_POOL 3
#define CX_HANDLES 64
#define CX_STASH 64
#define CX_TRACE 65536

#define CX_NAMES 3
static const char *const cx_names[CX_NAMES] = {NULL, "", "A"};
#define CX_UUIDS 5
static const char *const cx_uuids[CX_UUIDS] = {
	NULL, "", "short", "01234567-89ab-cdef-0123-456789abcdef", "01234567-89ab-cdef-0123-456789abcdef0",
};

enum cx_kind {
	CX_INIT = 0,
	CX_FREE = 1,
	CX_CONTROL = 2,
	CX_CACHE = 3,
};

/* type: enum obs_obj_type (0-5, others passed through); settings, hotkey
 * data, object: 0 NULL, 1-2 a fixture object; name and uuid index the
 * choices; fail: 0 none, 1 the mutex, 2 the signal handler, 3 the proc
 * handler. */
struct oracle_cx_op {
	uint8_t kind;
	uint8_t context;
	uint8_t type;
	uint8_t private;
	uint8_t settings;
	uint8_t hotkey;
	uint8_t name;
	uint8_t uuid;
	uint8_t fail;
	uint8_t object;
};

typedef bool (*cx_init_fn)(struct obs_context_data *, enum obs_obj_type, obs_data_t *, const char *, const char *,
			   obs_data_t *, bool);
typedef void (*cx_free_fn)(struct obs_context_data *);
typedef void (*cx_control_fn)(struct obs_context_data *, void *, obs_destroy_cb);

struct cx_fixture {
	struct obs_context_data contexts[CX_POOL];
	bool live[CX_POOL];
	char handles[CX_HANDLES];
	size_t next_handle;
	char data[2];
	char objects[2];
	obs_weak_object_t *stash[CX_STASH];
	size_t stashed;
	uint8_t fail;
	unsigned generated;
	long long unnamed;
	char trace[CX_TRACE];
	size_t trace_len;
};

#if defined(_MSC_VER)
static __declspec(thread) struct cx_fixture *cx_current;
#else
static _Thread_local struct cx_fixture *cx_current;
#endif

static void cx_event(char value)
{
	struct cx_fixture *f = cx_current;
	if (f->trace_len + 1 < sizeof(f->trace)) {
		f->trace[f->trace_len++] = value;
		f->trace[f->trace_len] = '\0';
	}
}

static void cx_text(const char *text)
{
	if (!text) {
		cx_event('~');
		return;
	}
	cx_event('"');
	while (*text)
		cx_event(*text++);
	cx_event('"');
}

static char cx_digit(size_t value)
{
	return (char)('0' + (int)(value % 10));
}

/* A context's own field is 'a' + i, a handler 'A' + its index, settings
 * '0'/'1', an object 'o'/'p'; NULL is '~', anything else '?'. */
static char cx_context_label(const struct cx_fixture *f, const void *pointer)
{
	for (size_t i = 0; i < CX_POOL; i++) {
		const char *base = (const char *)&f->contexts[i];
		if ((const char *)pointer >= base && (const char *)pointer < base + sizeof(f->contexts[i]))
			return (char)('a' + (int)i);
	}
	return pointer ? '?' : '~';
}

static char cx_handle_label(const struct cx_fixture *f, const void *handle)
{
	if (!handle)
		return '~';
	const char *pointer = handle;
	if (pointer >= f->handles && pointer < f->handles + CX_HANDLES)
		return (char)('A' + (int)((pointer - f->handles) % 26));
	return '?';
}

static char cx_data_label(const struct cx_fixture *f, const void *data)
{
	if (!data)
		return '~';
	if (data == &f->data[0])
		return '0';
	if (data == &f->data[1])
		return '1';
	return '?';
}

static char cx_object_label(const struct cx_fixture *f, const void *object)
{
	if (!object)
		return '~';
	if (object == &f->objects[0])
		return 'o';
	if (object == &f->objects[1])
		return 'p';
	return '?';
}

static void *cx_handle(char what, uint8_t step)
{
	struct cx_fixture *f = cx_current;
	cx_event(what);
	if (f->fail == step) {
		cx_event('!');
		return NULL;
	}
	void *handle = &f->handles[f->next_handle % CX_HANDLES];
	f->next_handle++;
	cx_event(cx_handle_label(f, handle));
	return handle;
}

/* 'M' and the context whose mutex it is; '!' when made to fail. */
static int cx_mutex_init(pthread_mutex_t *mutex, const pthread_mutexattr_t *attr)
{
	struct cx_fixture *f = cx_current;
	cx_event('M');
	cx_event(cx_context_label(f, mutex));
	cx_event(attr ? '?' : '-');
	if (f->fail == 1) {
		cx_event('!');
		return 1;
	}
	return 0;
}

static int cx_mutex_destroy(pthread_mutex_t *mutex)
{
	cx_event('m');
	cx_event(cx_context_label(cx_current, mutex));
	return 0;
}

static signal_handler_t *cx_signal_create(void)
{
	return cx_handle('S', 2);
}

static void cx_signal_destroy(signal_handler_t *handler)
{
	cx_event('s');
	cx_event(cx_handle_label(cx_current, handler));
}

static proc_handler_t *cx_proc_create(void)
{
	return cx_handle('P', 3);
}

static void cx_proc_destroy(proc_handler_t *handler)
{
	cx_event('p');
	cx_event(cx_handle_label(cx_current, handler));
}

/* 'G', then "generated-<n>". */
static char *cx_generate_uuid(void)
{
	struct cx_fixture *f = cx_current;
	char uuid[32];
	snprintf(uuid, sizeof(uuid), "generated-%u", f->generated++);
	cx_event('G');
	return bstrdup(uuid);
}

/* 'D', the name, 'p' for private; then the copy. */
static char *cx_dup_name(const char *name, bool private)
{
	struct cx_fixture *f = cx_current;
	cx_event('D');
	cx_text(name);
	cx_event(private ? 'p' : 'q');
	char *copy;
	if (name && *name) {
		copy = bstrdup(name);
	} else if (private && !name) {
		copy = NULL;
	} else {
		char unnamed[32];
		snprintf(unnamed, sizeof(unnamed), "__unnamed%04lld", f->unnamed++);
		copy = bstrdup(unnamed);
	}
	cx_text(copy);
	return copy;
}

static obs_data_t *cx_data_newref(obs_data_t *data)
{
	cx_event('N');
	cx_event(cx_data_label(cx_current, data));
	return data;
}

static void cx_data_release(obs_data_t *data)
{
	cx_event('n');
	cx_event(cx_data_label(cx_current, data));
}

static void cx_hotkeys_release(struct obs_context_data *context)
{
	cx_event('H');
	cx_event(cx_context_label(cx_current, context));
}

static void cx_remove(struct obs_context_data *context)
{
	cx_event('X');
	cx_event(cx_context_label(cx_current, context));
}

/* 'F' and the string freed (every bfree() of the trio frees one). */
static void cx_bfree(void *pointer)
{
	cx_event('F');
	cx_text(pointer);
	bfree(pointer);
}

bool oracle_obs_context_data_init(struct obs_context_data *context, enum obs_obj_type type, obs_data_t *settings,
				  const char *name, const char *uuid, obs_data_t *hotkey_data, bool private);
void oracle_obs_context_data_free(struct obs_context_data *context);
void oracle_obs_context_init_control(struct obs_context_data *context, void *object, obs_destroy_cb destroy);

/* The mingw build renames every pthread function on the command line
 * (w32-pthreads): keep that name for the rest of the file and use the
 * recorders only for the original and the adapters. */
#pragma push_macro("pthread_mutex_init")
#pragma push_macro("pthread_mutex_destroy")
#undef pthread_mutex_init
#undef pthread_mutex_destroy
#define pthread_mutex_init cx_mutex_init
#define pthread_mutex_destroy cx_mutex_destroy
#define signal_handler_create cx_signal_create
#define signal_handler_destroy cx_signal_destroy
#define proc_handler_create cx_proc_create
#define proc_handler_destroy cx_proc_destroy
#define os_generate_uuid cx_generate_uuid
#define dup_name cx_dup_name
#define obs_data_newref cx_data_newref
#define obs_data_release cx_data_release
#define obs_hotkeys_context_release cx_hotkeys_release
#define obs_context_data_remove cx_remove
#define bfree cx_bfree
#define obs_context_data_init oracle_obs_context_data_init
#define obs_context_data_free oracle_obs_context_data_free
#define obs_context_init_control oracle_obs_context_init_control
#include "libobs/obs-context-setup.c.h"
#undef obs_context_init_control
#undef obs_context_data_free
#undef obs_context_data_init
/* The setup adapter calls the runtime adapter's dup_name(); route it to this
 * fixture's recorder, as the original did before it moved to
 * obs-context-runtime-fields.c.h. */
#define obs_context_runtime_dup_name cx_dup_name

#include "context-setup-fields.inc"
#undef obs_context_runtime_dup_name

#undef bfree
#undef obs_context_data_remove
#undef obs_hotkeys_context_release
#undef obs_data_release
#undef obs_data_newref
#undef dup_name
#undef os_generate_uuid
#undef proc_handler_destroy
#undef proc_handler_create
#undef signal_handler_destroy
#undef signal_handler_create
#undef pthread_mutex_destroy
#undef pthread_mutex_init
#pragma pop_macro("pthread_mutex_destroy")
#pragma pop_macro("pthread_mutex_init")

static void cx_destroy_cb(void *object)
{
	(void)object;
}

static void cx_arm(struct cx_fixture *f)
{
	memset(f, 0, sizeof(*f));
	cx_current = f;
}

static void cx_stash_control(struct cx_fixture *f, struct obs_context_data *context)
{
	if (!context->control)
		return;
	if (f->stashed < CX_STASH)
		f->stash[f->stashed++] = context->control;
	else
		bfree(context->control);
	context->control = NULL;
}

/* '|', then per context: type, 'p' for private, signals, procs, UUID,
 * name, settings, hotkey data, rename-cache size, control object ('~'
 * without a control block) and 'd' for the fixture's destroy callback;
 * '.' ends the step. */
static void cx_summary(struct cx_fixture *f)
{
	cx_event('|');
	for (size_t i = 0; i < CX_POOL; i++) {
		struct obs_context_data *context = &f->contexts[i];
		cx_event(cx_digit((size_t)context->type));
		cx_event(context->private ? 'p' : 'q');
		cx_event(cx_handle_label(f, context->signals));
		cx_event(cx_handle_label(f, context->procs));
		cx_text(context->uuid);
		cx_text(context->name);
		cx_event(cx_data_label(f, context->settings));
		cx_event(cx_data_label(f, context->hotkey_data));
		cx_event(cx_digit(context->rename_cache.num));
		cx_event(context->control ? cx_object_label(f, context->control->object) : '~');
		cx_event(context->destroy == cx_destroy_cb ? 'd' : (context->destroy ? '?' : '~'));
		cx_event(',');
	}
	cx_event('.');
}

static void cx_disarm(struct cx_fixture *f)
{
	for (size_t i = 0; i < CX_POOL; i++) {
		struct obs_context_data *context = &f->contexts[i];
		bfree(context->name);
		bfree((void *)(uintptr_t)context->uuid);
		for (size_t n = 0; n < context->rename_cache.num; n++)
			bfree(context->rename_cache.array[n]);
		da_free(context->rename_cache);
		cx_stash_control(f, context);
	}
	for (size_t i = 0; i < f->stashed; i++)
		bfree(f->stash[i]);
	cx_current = NULL;
}

static obs_data_t *cx_data(struct cx_fixture *f, uint8_t choice)
{
	choice %= 3;
	return choice ? (obs_data_t *)(void *)&f->data[choice - 1] : NULL;
}

static void cx_step(struct cx_fixture *f, cx_init_fn init, cx_free_fn free_fn, cx_control_fn control,
		    const struct oracle_cx_op *op)
{
	size_t i = op->context % CX_POOL;
	struct obs_context_data *context = &f->contexts[i];

	cx_event('>');
	cx_event((char)('0' + op->kind));
	cx_event((char)('a' + (int)i));
	switch (op->kind) {
	case CX_INIT: {
		if (f->live[i]) {
			cx_event('-');
			return;
		}
		enum obs_obj_type type = (enum obs_obj_type)(op->type % 7);
		f->fail = op->fail % 4;
		bool ok = init(context, type, cx_data(f, op->settings), cx_names[op->name % CX_NAMES],
			       cx_uuids[op->uuid % CX_UUIDS], cx_data(f, op->hotkey), op->private & 1);
		f->fail = 0;
		cx_event(ok ? 'T' : 'f');
		f->live[i] = ok;
		break;
	}
	case CX_FREE:
		/* The control block outlives the context (its weak references
		 * free it), as in libobs. */
		cx_stash_control(f, context);
		free_fn(context);
		f->live[i] = false;
		break;
	case CX_CONTROL: {
		if (context->control) {
			cx_event('-');
			return;
		}
		uint8_t object = op->object % 3;
		control(context, object ? &f->objects[object - 1] : NULL, (op->object / 3) & 1 ? NULL : cx_destroy_cb);
		break;
	}
	case CX_CACHE: {
		if (!f->live[i]) {
			cx_event('-');
			return;
		}
		char name[16];
		snprintf(name, sizeof(name), "old-%zu", context->rename_cache.num);
		char *copy = bstrdup(name);
		da_push_back(context->rename_cache, &copy);
		break;
	}
	default:
		cx_event('-');
		return;
	}
	cx_summary(f);
}

/* Runs `count` steps with the original (NULL candidates) or the candidates
 * and copies the trace, NUL-terminated, into `out`; returns its length, or
 * SIZE_MAX when out of memory. */
size_t oracle_context_setup_run(cx_init_fn init, cx_free_fn free_fn, cx_control_fn control,
				const struct oracle_cx_op *ops, size_t count, char *out, size_t cap);
size_t oracle_context_setup_run(cx_init_fn init, cx_free_fn free_fn, cx_control_fn control,
				const struct oracle_cx_op *ops, size_t count, char *out, size_t cap)
{
	struct cx_fixture *f = malloc(sizeof(*f));
	if (!f)
		return SIZE_MAX;
	cx_arm(f);
	for (size_t i = 0; i < count; i++)
		cx_step(f, init ? init : oracle_obs_context_data_init, free_fn ? free_fn : oracle_obs_context_data_free,
			control ? control : oracle_obs_context_init_control, &ops[i]);
	size_t len = f->trace_len < cap ? f->trace_len : (cap ? cap - 1 : 0);
	if (cap) {
		memcpy(out, f->trace, len);
		out[len] = '\0';
	}
	cx_disarm(f);
	free(f);
	return len;
}
