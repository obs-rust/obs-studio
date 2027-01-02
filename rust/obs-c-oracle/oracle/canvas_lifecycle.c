/* Tier 3: the unchanged extracted canvas lifecycle
 * (libobs/obs-canvas-lifecycle.c.h, obs-canvas-public-constructors.c.h and
 * obs-canvas-save-load.c.h) and the Rust shim on one recording fixture.
 *
 * The fixture owns one real-layout canvas per run (allocated by the alloc
 * adapter), the source list with up to CL_SOURCES entries and their scene
 * flags, strong references and wait mutexes, the core's mix sentinel and
 * mutex addresses, the tables' presence, and the saved data's values. Every
 * adapter of obs-canvas-lifecycle-fields.c.h is defined here against that
 * fixture. The original C reaches the same recording stand-ins through
 * macros that redirect its libobs calls, so the log of calls compares
 * exactly; the operations with no call in the C (flags, the info copy, the
 * source links) are recorded in the final state instead.
 *
 * The probes run the original and a candidate on identically armed fixtures
 * and report whether the call log and the final state match. Mutants over
 * the same adapters prove the probes catch a broken step. No graphics device,
 * no real core, no real mutex and no real data object is touched. */
#define _NO_CRT_STDIO_INLINE
#include <stdarg.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "libobs/build/libobs.pch.h"

#define CL_LOG 8192
#define CL_SOURCES 4

struct cl_case {
	uint32_t flags;
	bool private_canvas;
	bool has_ovi;
	uint32_t ovi_width;
	bool context_fails;
	bool signals_fail;
	bool mutex_fails;
	bool mix_works;
	bool data_fails;
	uint32_t sources;
	uint32_t scene_mask;
	bool all_wait;
	const char *name;
	const char *uuid;
	int64_t load_flags;
	bool load_private;
	const char *load_name;
	const char *load_uuid;
};

struct cl_fixture {
	struct obs_core core;
	struct obs_canvas *canvas;
	struct obs_source sources[CL_SOURCES];
	bool list_taken;
	struct obs_core_video_mix mix;
	struct cl_case c;
	bool uuid_table;
	bool name_table;
	int refs[CL_SOURCES];
	char log[CL_LOG];
	size_t log_len;
	bool overflow;
};

static _Thread_local struct cl_fixture *cl_current;

static struct cl_fixture *cl_f(void)
{
	return cl_current;
}

static void cl_put(const char *text)
{
	struct cl_fixture *f = cl_f();
	size_t len = strlen(text);
	if (f->log_len + len >= CL_LOG) {
		f->overflow = true;
		return;
	}
	memcpy(f->log + f->log_len, text, len + 1);
	f->log_len += len;
}

static void cl_put_u(unsigned long long value)
{
	char digits[24];
	size_t at = sizeof(digits) - 1;
	digits[at] = '\0';
	do {
		digits[--at] = (char)('0' + value % 10);
		value /= 10;
	} while (value && at);
	cl_put(digits + at);
}

static void cl_put_i(long long value)
{
	if (value < 0) {
		cl_put("-");
		cl_put_u((unsigned long long)(-(value + 1)) + 1);
	} else {
		cl_put_u((unsigned long long)value);
	}
}

static const char *cl_text(const char *text)
{
	return text ? text : "<null>";
}

/* The context owns its name, as obs_context_data_init() does; the fixture
 * copies it and frees it where the C's context teardown would. */
static char *cl_own(const char *text)
{
	return text ? bstrdup(text) : NULL;
}

/* The source's index in the fixture, or -1. */
static int cl_source_index(const void *pointer)
{
	struct cl_fixture *f = cl_f();
	for (int i = 0; i < CL_SOURCES; i++) {
		if (pointer == &f->sources[i])
			return i;
	}
	return -1;
}

/* --- the fixture adapters, under the real names of
 * obs-canvas-lifecycle-fields.c.h --- */

/* The production adapters declare these; the oracle defines them against
 * its fixture with the same signatures, so the Rust shims and the original
 * C reach identical prototypes under -Wmissing-prototypes. */
void *obs_canvas_lifecycle_alloc(void);
void obs_canvas_lifecycle_free(void *canvas);
void obs_canvas_lifecycle_set_flags(obs_canvas_t *canvas, uint32_t flags);
bool obs_canvas_lifecycle_context_init(obs_canvas_t *canvas, const char *name, const char *uuid, bool private);
void obs_canvas_lifecycle_context_free(obs_canvas_t *canvas);
bool obs_canvas_lifecycle_add_signals(obs_canvas_t *canvas);
bool obs_canvas_lifecycle_init_mutex(obs_canvas_t *canvas);
void obs_canvas_lifecycle_view_init(obs_canvas_t *canvas, bool main_view);
void obs_canvas_lifecycle_init_control(obs_canvas_t *canvas);
void obs_canvas_lifecycle_store_info(obs_canvas_t *canvas, const struct obs_video_info *ovi);
void obs_canvas_lifecycle_create_mix(obs_canvas_t *canvas);
void obs_canvas_lifecycle_insert_uuid(obs_canvas_t *canvas);
void obs_canvas_lifecycle_insert_name(obs_canvas_t *canvas);
void obs_canvas_lifecycle_signal_create(obs_canvas_t *canvas);
void obs_canvas_lifecycle_log_created(obs_canvas_t *canvas, bool private);
void obs_canvas_lifecycle_signal_destroy(obs_canvas_t *canvas);
void obs_canvas_lifecycle_clear_mix(obs_canvas_t *canvas);
void obs_canvas_lifecycle_remove_mix(obs_canvas_t *canvas);
void obs_canvas_lifecycle_lock_sources(obs_canvas_t *canvas);
void obs_canvas_lifecycle_unlock_sources(obs_canvas_t *canvas);
void obs_canvas_lifecycle_source_unlisted(void *source);
void *obs_canvas_lifecycle_take_source(obs_canvas_t *canvas);
bool obs_canvas_lifecycle_source_waits_on_canvas(void *source, const obs_canvas_t *canvas);
void obs_canvas_lifecycle_source_wait_on_global(void *source);
bool obs_canvas_lifecycle_source_is_scene(void *source);
void obs_canvas_lifecycle_source_release(void *source);
void obs_canvas_lifecycle_remove_uuid(obs_canvas_t *canvas);
bool obs_canvas_lifecycle_is_private(const obs_canvas_t *canvas);
void obs_canvas_lifecycle_remove_name(obs_canvas_t *canvas);
void obs_canvas_lifecycle_log_destroyed(obs_canvas_t *canvas);
void obs_canvas_lifecycle_destroy_mutex(obs_canvas_t *canvas);
void obs_canvas_lifecycle_view_free(obs_canvas_t *canvas);
void obs_canvas_lifecycle_signal_video_reset(obs_canvas_t *canvas);
bool obs_canvas_lifecycle_has_mix(const obs_canvas_t *canvas);
void *obs_canvas_lifecycle_data_create(void);
void obs_canvas_lifecycle_save_name(obs_canvas_t *canvas, obs_data_t *data);
void obs_canvas_lifecycle_save_uuid(obs_canvas_t *canvas, obs_data_t *data);
void obs_canvas_lifecycle_save_private(obs_canvas_t *canvas, obs_data_t *data);
void obs_canvas_lifecycle_save_flags(obs_canvas_t *canvas, obs_data_t *data);
const char *obs_canvas_lifecycle_load_name(obs_data_t *data);
const char *obs_canvas_lifecycle_load_uuid(obs_data_t *data);
bool obs_canvas_lifecycle_load_private(obs_data_t *data);
long long obs_canvas_lifecycle_load_flags(obs_data_t *data);
const char *obs_canvas_lifecycle_main_name(void);
const char *obs_canvas_lifecycle_main_uuid(void);

/* 'A': one allocation of the real canvas layout. */
void *obs_canvas_lifecycle_alloc(void)
{
	struct cl_fixture *f = cl_f();
	f->canvas = calloc(1, sizeof(*f->canvas));
	cl_put("A;");
	return f->canvas;
}

/* 'F' and the canvas's final fields before it is freed. */
void obs_canvas_lifecycle_free(void *canvas)
{
	struct cl_fixture *f = cl_f();
	obs_canvas_t *c = canvas;
	cl_put("F");
	if (c) {
		cl_put("(flags=");
		cl_put_u(c->flags);
		cl_put(",name=");
		cl_put(cl_text(c->context.name));
		cl_put(",uuid=");
		cl_put(cl_text(c->context.uuid));
		cl_put(",private=");
		cl_put_u(c->context.private ? 1 : 0);
		cl_put(",mix=");
		cl_put_u(c->mix ? 1 : 0);
	}
	cl_put(");");
	bfree(c->context.name);
	free(c);
	f->canvas = NULL;
}

void obs_canvas_lifecycle_set_flags(obs_canvas_t *canvas, uint32_t flags)
{
	canvas->flags = flags;
}

bool obs_canvas_lifecycle_context_init(obs_canvas_t *canvas, const char *name, const char *uuid, bool private)
{
	struct cl_fixture *f = cl_f();
	cl_put("C(name=");
	cl_put(cl_text(name));
	cl_put(",uuid=");
	cl_put(cl_text(uuid));
	cl_put(",private=");
	cl_put_u(private ? 1 : 0);
	cl_put(");");
	canvas->context.name = cl_own(name);
	canvas->context.uuid = uuid;
	canvas->context.private = private;
	return !f->c.context_fails;
}

void obs_canvas_lifecycle_context_free(obs_canvas_t *canvas)
{
	(void)canvas;
	cl_put("X;");
}

bool obs_canvas_lifecycle_add_signals(obs_canvas_t *canvas)
{
	struct cl_fixture *f = cl_f();
	(void)canvas;
	cl_put("S;");
	return !f->c.signals_fail;
}

bool obs_canvas_lifecycle_init_mutex(obs_canvas_t *canvas)
{
	struct cl_fixture *f = cl_f();
	(void)canvas;
	cl_put("M;");
	return !f->c.mutex_fails;
}

void obs_canvas_lifecycle_view_init(obs_canvas_t *canvas, bool main_view)
{
	(void)canvas;
	cl_put("V(");
	cl_put_u(main_view ? 1 : 0);
	cl_put(");");
}

void obs_canvas_lifecycle_init_control(obs_canvas_t *canvas)
{
	(void)canvas;
	cl_put("K;");
}

/* No call in the C: the copy is recorded by the final state. */
void obs_canvas_lifecycle_store_info(obs_canvas_t *canvas, const struct obs_video_info *ovi)
{
	canvas->ovi = *ovi;
}

/* 'T': the mix creation, the view and mix_audio writes and the list push,
 * exactly the C's creation body. */
static struct obs_core_video_mix *cl_new_mix(void)
{
	struct cl_fixture *f = cl_f();
	cl_put("T(");
	cl_put_u(f->c.mix_works ? 1 : 0);
	cl_put(");");
	return f->c.mix_works ? &f->mix : NULL;
}

static void cl_push(void)
{
	cl_put("P;");
}

void obs_canvas_lifecycle_create_mix(obs_canvas_t *canvas)
{
	canvas->mix = cl_new_mix();
	if (canvas->mix) {
		canvas->mix->view = &canvas->view;
		canvas->mix->mix_audio = obs_canvas_rules_mix_audio(canvas->flags);
		cl_push();
	}
}

void obs_canvas_lifecycle_insert_uuid(obs_canvas_t *canvas)
{
	struct cl_fixture *f = cl_f();
	(void)canvas;
	f->uuid_table = true;
	cl_put("U;");
}

void obs_canvas_lifecycle_insert_name(obs_canvas_t *canvas)
{
	struct cl_fixture *f = cl_f();
	(void)canvas;
	f->name_table = true;
	cl_put("N;");
}

static void cl_signal(const char *global, const char *local)
{
	cl_put("G(");
	cl_put(cl_text(global));
	cl_put(",");
	cl_put(cl_text(local));
	cl_put(");");
}

void obs_canvas_lifecycle_signal_create(obs_canvas_t *canvas)
{
	(void)canvas;
	cl_signal("canvas_create", NULL);
}

static void cl_blog(const char *format, ...)
{
	va_list args;
	va_start(args, format);
	const char *a = va_arg(args, const char *);
	const char *b = va_arg(args, const char *);
	const char *c = va_arg(args, const char *);
	va_end(args);
	cl_put("L(");
	cl_put(format);
	cl_put("|");
	cl_put(cl_text(a));
	cl_put("|");
	cl_put(cl_text(b));
	cl_put("|");
	cl_put(cl_text(c));
	cl_put(");");
}

void obs_canvas_lifecycle_log_created(obs_canvas_t *canvas, bool private)
{
	cl_blog("%scanvas '%s' (%s) created", private ? "private " : "", canvas->context.name, canvas->context.uuid);
}

void obs_canvas_lifecycle_signal_destroy(obs_canvas_t *canvas)
{
	(void)canvas;
	cl_signal("canvas_destroy", "destroy");
}

/* The destroy probes run on a thread that never renders. The deferral is Rust
 * only (#7763); Tier 1 and test_canvas_render_release cover it. */
bool obs_canvas_lifecycle_on_media_thread(void);
bool obs_canvas_lifecycle_on_media_thread(void)
{
	return false;
}

bool obs_canvas_lifecycle_mixes_held(void);
bool obs_canvas_lifecycle_mixes_held(void)
{
	return false;
}

bool obs_canvas_lifecycle_queue_destroy(obs_canvas_t *canvas);
bool obs_canvas_lifecycle_queue_destroy(obs_canvas_t *canvas)
{
	(void)canvas;
	return false;
}

void obs_canvas_lifecycle_clear_mix(obs_canvas_t *canvas)
{
	cl_put("Q(");
	cl_put_u(canvas->mix ? 1 : 0);
	cl_put(");");
	canvas->mix = NULL;
}

/* The Rust destroy takes the mix off the canvas's view and leaves the free to
 * the graphics thread (#7707); the C destroy frees it at once. This fixture has
 * no outputs, encoders or graphics thread, so both leave the canvas without its
 * mix, recorded alike. test_canvas_release_active_output covers the difference. */
void obs_canvas_lifecycle_remove_mix(obs_canvas_t *canvas)
{
	obs_canvas_lifecycle_clear_mix(canvas);
}

/* The Rust walks the list under the canvas's mutex and marks each source it
 * took out (#7744); the C has neither, so they are not recorded. Tier 1 checks
 * where they are. */
void obs_canvas_lifecycle_lock_sources(obs_canvas_t *canvas)
{
	(void)canvas;
}

void obs_canvas_lifecycle_unlock_sources(obs_canvas_t *canvas)
{
	(void)canvas;
}

void obs_canvas_lifecycle_source_unlisted(void *source)
{
	(void)source;
}

static void cl_hash_clear(void)
{
	cl_put("H;");
}

/* The Rust takes the sources out one by one; the first time stands for the C's
 * HASH_CLEAR. */
void *obs_canvas_lifecycle_take_source(obs_canvas_t *canvas)
{
	obs_source_t *source = canvas->sources;

	if (!cl_f()->list_taken)
		cl_hash_clear();
	cl_f()->list_taken = true;
	if (source)
		canvas->sources = (obs_source_t *)source->context.hh.next;
	return source;
}

bool obs_canvas_lifecycle_source_waits_on_canvas(void *source, const obs_canvas_t *canvas)
{
	return ((obs_source_t *)source)->context.mutex == &canvas->sources_mutex;
}

void obs_canvas_lifecycle_source_wait_on_global(void *source)
{
	((obs_source_t *)source)->context.mutex = &cl_f()->core.data.sources_mutex;
}

bool obs_canvas_lifecycle_source_is_scene(void *source)
{
	int index = cl_source_index(source);
	cl_put("I(");
	cl_put_i(index);
	cl_put(");");
	return index >= 0 && (cl_f()->c.scene_mask & (1u << index)) != 0;
}

void obs_canvas_lifecycle_source_release(void *source)
{
	int index = cl_source_index(source);
	cl_put("R(");
	cl_put_i(index);
	cl_put(");");
	if (index >= 0)
		cl_f()->refs[index]--;
}

void obs_canvas_lifecycle_remove_uuid(obs_canvas_t *canvas)
{
	struct cl_fixture *f = cl_f();
	(void)canvas;
	f->uuid_table = false;
	cl_put("u;");
}

bool obs_canvas_lifecycle_is_private(const obs_canvas_t *canvas)
{
	return canvas->context.private;
}

void obs_canvas_lifecycle_remove_name(obs_canvas_t *canvas)
{
	struct cl_fixture *f = cl_f();
	(void)canvas;
	f->name_table = false;
	cl_put("n;");
}

void obs_canvas_lifecycle_log_destroyed(obs_canvas_t *canvas)
{
	cl_blog("%scanvas '%s' (%s) destroyed", canvas->context.private ? "private " : "", canvas->context.name,
		canvas->context.uuid);
}

void obs_canvas_lifecycle_destroy_mutex(obs_canvas_t *canvas)
{
	(void)canvas;
	cl_put("D;");
}

void obs_canvas_lifecycle_view_free(obs_canvas_t *canvas)
{
	(void)canvas;
	cl_put("W;");
}

void obs_canvas_lifecycle_signal_video_reset(obs_canvas_t *canvas)
{
	(void)canvas;
	cl_signal("canvas_video_reset", "video_reset");
}

bool obs_canvas_lifecycle_has_mix(const obs_canvas_t *canvas)
{
	return canvas->mix != NULL;
}

static void *const CL_DATA = (void *)(uintptr_t)0x1;

void *obs_canvas_lifecycle_data_create(void)
{
	cl_put("dt;");
	return cl_f()->c.data_fails ? NULL : CL_DATA;
}

static void cl_save_string(const char *key, const char *value)
{
	cl_put("["
	       "s:");
	cl_put(key);
	cl_put("=");
	cl_put(cl_text(value));
	cl_put("];");
}

static void cl_save_bool(const char *key, bool value)
{
	cl_put("[b:");
	cl_put(key);
	cl_put("=");
	cl_put_u(value ? 1 : 0);
	cl_put("];");
}

static void cl_save_int(const char *key, long long value)
{
	cl_put("[i:");
	cl_put(key);
	cl_put("=");
	cl_put_i(value);
	cl_put("];");
}

void obs_canvas_lifecycle_save_name(obs_canvas_t *canvas, obs_data_t *data)
{
	(void)data;
	cl_save_string("name", canvas->context.name);
}

void obs_canvas_lifecycle_save_uuid(obs_canvas_t *canvas, obs_data_t *data)
{
	(void)data;
	cl_save_string("uuid", canvas->context.uuid);
}

void obs_canvas_lifecycle_save_private(obs_canvas_t *canvas, obs_data_t *data)
{
	(void)data;
	cl_save_bool("private", canvas->context.private);
}

void obs_canvas_lifecycle_save_flags(obs_canvas_t *canvas, obs_data_t *data)
{
	(void)data;
	cl_save_int("flags", canvas->flags);
}

static const char *cl_load_text(const char *key)
{
	cl_put("[l:");
	cl_put(key);
	cl_put("];");
	return strcmp(key, "name") == 0 ? cl_f()->c.load_name : cl_f()->c.load_uuid;
}

static bool cl_load_bool(const char *key)
{
	cl_put("[l:");
	cl_put(key);
	cl_put("];");
	return cl_f()->c.load_private;
}

static long long cl_load_int(const char *key)
{
	cl_put("[l:");
	cl_put(key);
	cl_put("];");
	return cl_f()->c.load_flags;
}

const char *obs_canvas_lifecycle_load_name(obs_data_t *data)
{
	(void)data;
	return cl_load_text("name");
}

const char *obs_canvas_lifecycle_load_uuid(obs_data_t *data)
{
	(void)data;
	return cl_load_text("uuid");
}

bool obs_canvas_lifecycle_load_private(obs_data_t *data)
{
	(void)data;
	return cl_load_bool("private");
}

long long obs_canvas_lifecycle_load_flags(obs_data_t *data)
{
	(void)data;
	return cl_load_int("flags");
}

static const char *const CL_MAIN_NAME = "Main";
static const char *const CL_MAIN_UUID = "6c69626f-6273-4c00-9d88-c5136d61696e";

const char *obs_canvas_lifecycle_main_name(void)
{
	return CL_MAIN_NAME;
}

const char *obs_canvas_lifecycle_main_uuid(void)
{
	return CL_MAIN_UUID;
}

/* --- the original bodies, with their libobs calls redirected --- */

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#undef da_push_back
#undef HASH_CLEAR
/* Every macro references the arguments it does not pass on, so the oracle's
 * -Wall -Wextra -Werror build sees no argument-only variable as unused
 * (canvas_signals is the one such value). */
#define pthread_mutex_lock(m) ((void)(m))
#define pthread_mutex_unlock(m) ((void)(m))
#define da_push_back(a, v) ((void)(a), (void)(v), cl_push())
#define HASH_CLEAR(hh, head) ((head) = NULL, cl_hash_clear())
#define obs (&cl_f()->core)
#define bzalloc(size) ((void)(size), obs_canvas_lifecycle_alloc())
#define bfree(pointer) obs_canvas_lifecycle_free(pointer)
#define obs_context_data_init(ctx, type, settings, name, uuid, hotkey, private)                 \
	((void)(type), (void)(settings), (void)(hotkey),                                          \
	 obs_canvas_lifecycle_context_init((obs_canvas_t *)(void *)(ctx), name, uuid, private))
#define obs_context_data_free(ctx) obs_canvas_lifecycle_context_free((obs_canvas_t *)(void *)(ctx))
#define obs_context_init_control(ctx, object, destroy)                                            \
	((void)(object), (void)(destroy),                                                         \
	 obs_canvas_lifecycle_init_control((obs_canvas_t *)(void *)(ctx)))
#define obs_context_data_insert_uuid(ctx, mutex, head)                                            \
	((void)(mutex), (void)(head),                                                             \
	 obs_canvas_lifecycle_insert_uuid((obs_canvas_t *)(void *)(ctx)))
#define obs_context_data_insert_name(ctx, mutex, head)                                            \
	((void)(mutex), (void)(head),                                                             \
	 obs_canvas_lifecycle_insert_name((obs_canvas_t *)(void *)(ctx)))
#define obs_context_data_remove_uuid(ctx, mutex, head)                                            \
	((void)(mutex), (void)(head),                                                             \
	 obs_canvas_lifecycle_remove_uuid((obs_canvas_t *)(void *)(ctx)))
#define obs_context_data_remove_name(ctx, mutex, head)                                            \
	((void)(mutex), (void)(head),                                                             \
	 obs_canvas_lifecycle_remove_name((obs_canvas_t *)(void *)(ctx)))
#define signal_handler_add_array(handler, array)                                                  \
	((void)(handler), (void)(array), obs_canvas_lifecycle_add_signals(NULL))
#define pthread_mutex_init_recursive(mutex)                                                       \
	((void)(mutex), obs_canvas_lifecycle_init_mutex(NULL) ? 0 : 1)
#undef pthread_mutex_destroy
#define pthread_mutex_destroy(mutex) ((void)(mutex), obs_canvas_lifecycle_destroy_mutex(NULL))
#define obs_view_init(view, type)                                                                 \
	((void)(view), obs_canvas_lifecycle_view_init(NULL, (type) == MAIN_VIEW))
#define obs_view_free(view) ((void)(view), obs_canvas_lifecycle_view_free(NULL))
#define obs_create_video_mix(ovi) ((void)(ovi), cl_new_mix())
#define canvas_dosignal(canvas, global, local) ((void)(canvas), cl_signal(global, local))
#define blog(level, format, ...) ((void)(level), cl_blog(format, __VA_ARGS__))
#define obs_canvas_clear_mix(canvas) obs_canvas_lifecycle_clear_mix(canvas)
#define obs_source_is_scene(source) obs_canvas_lifecycle_source_is_scene(source)
#define obs_source_release(source) obs_canvas_lifecycle_source_release(source)
#define obs_data_create() obs_canvas_lifecycle_data_create()
#define obs_data_set_string(data, key, value) ((void)(data), cl_save_string(key, value))
#define obs_data_set_bool(data, key, value) ((void)(data), cl_save_bool(key, value))
#define obs_data_set_int(data, key, value) ((void)(data), cl_save_int(key, value))
#define obs_data_get_string(data, key) ((void)(data), cl_load_text(key))
#define obs_data_get_bool(data, key) ((void)(data), cl_load_bool(key))
#define obs_data_get_int(data, key) ((void)(data), cl_load_int(key))
obs_canvas_t *oracle_obs_canvas_create(const char *name, struct obs_video_info *ovi, uint32_t flags);
obs_canvas_t *oracle_obs_canvas_create_private(const char *name, struct obs_video_info *ovi, uint32_t flags);
obs_canvas_t *oracle_obs_create_main_canvas(void);
void oracle_obs_canvas_destroy(obs_canvas_t *canvas);
bool oracle_obs_canvas_reset_video_internal(obs_canvas_t *canvas, struct obs_video_info *ovi);
obs_data_t *oracle_obs_save_canvas(obs_canvas_t *canvas);
obs_canvas_t *oracle_obs_load_canvas(obs_data_t *data);
#define obs_canvas_create oracle_obs_canvas_create
#define obs_canvas_create_private oracle_obs_canvas_create_private
#define obs_create_main_canvas oracle_obs_create_main_canvas
#define obs_canvas_destroy oracle_obs_canvas_destroy
#define obs_canvas_reset_video_internal oracle_obs_canvas_reset_video_internal
#define obs_save_canvas oracle_obs_save_canvas
#define obs_load_canvas oracle_obs_load_canvas
#include "canvas-lifecycle.inc"
#include "canvas-public-constructors.inc"
#include "canvas-save-load.inc"
#undef obs_load_canvas
#undef obs_save_canvas
#undef obs_canvas_reset_video_internal
#undef obs_canvas_destroy
#undef obs_create_main_canvas
#undef obs_canvas_create_private
#undef obs_canvas_create
#undef obs_data_get_int
#undef obs_data_get_bool
#undef obs_data_get_string
#undef obs_data_set_int
#undef obs_data_set_bool
#undef obs_data_set_string
#undef obs_data_create
#undef obs_source_release
#undef obs_source_is_scene
#undef obs_canvas_clear_mix
#undef blog
#undef canvas_dosignal
#undef obs_create_video_mix
#undef obs_view_free
#undef obs_view_init
#undef pthread_mutex_destroy
#undef pthread_mutex_init_recursive
#undef signal_handler_add_array
#undef obs_context_data_remove_name
#undef obs_context_data_remove_uuid
#undef obs_context_data_insert_name
#undef obs_context_data_insert_uuid
#undef obs_context_init_control
#undef obs_context_data_free
#undef obs_context_data_init
#undef bfree
#undef bzalloc
#undef obs
#undef HASH_CLEAR
#undef da_push_back
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

/* --- arming, running and comparing --- */

static void cl_arm(const struct cl_case *c)
{
	struct cl_fixture *f = malloc(sizeof(*f));
	memset(f, 0, sizeof(*f));
	f->c = *c;
	cl_current = f;
	uint32_t count = c->sources > CL_SOURCES ? CL_SOURCES : c->sources;
	for (uint32_t i = 0; i < CL_SOURCES; i++) {
		f->refs[i] = 1;
		f->sources[i].context.hh.next = i + 1 < count ? &f->sources[i + 1] : NULL;
	}
}

static void cl_finish(void)
{
	struct cl_fixture *f = cl_f();
	if (f->canvas) {
		/* The caller already observed it (create/destroy record it at the
		 * free); free a canvas a probe still holds, with the name its
		 * context owns. */
		bfree(f->canvas->context.name);
		free(f->canvas);
	}
	free(f);
	cl_current = NULL;
}

/* The state a probe compares after the run: table presence and the source
 * references the destroy walk may have released. */
static void cl_observe(void)
{
	struct cl_fixture *f = cl_f();
	if (f->canvas) {
		cl_put("|C(flags=");
		cl_put_u(f->canvas->flags);
		cl_put(",name=");
		cl_put(cl_text(f->canvas->context.name));
		cl_put(",uuid=");
		cl_put(cl_text(f->canvas->context.uuid));
		cl_put(",private=");
		cl_put_u(f->canvas->context.private ? 1 : 0);
		cl_put(",mix=");
		cl_put_u(f->canvas->mix ? 1 : 0);
		cl_put(")");
	}
	cl_put("|uuid_table=");
	cl_put_u(f->uuid_table ? 1 : 0);
	cl_put(",name_table=");
	cl_put_u(f->name_table ? 1 : 0);
	for (int i = 0; i < CL_SOURCES; i++) {
		cl_put(",ref");
		cl_put_u((unsigned long long)i);
		cl_put("=");
		cl_put_u((unsigned long long)f->refs[i]);
	}
}

/* Fills the canvas a destroy, save or reset probe starts from. */
static void cl_seed_canvas(void)
{
	struct cl_fixture *f = cl_f();
	obs_canvas_t *canvas = obs_canvas_lifecycle_alloc();
	canvas->flags = f->c.flags;
	canvas->context.name = cl_own(f->c.name);
	canvas->context.uuid = f->c.uuid;
	canvas->context.private = f->c.private_canvas;
	if (f->c.has_ovi) {
		canvas->ovi.base_width = f->c.ovi_width;
		canvas->ovi.output_width = f->c.ovi_width;
	}
	if (f->c.mix_works) {
		canvas->mix = &f->mix;
	}
	if (f->c.sources) {
		uint32_t count = f->c.sources > CL_SOURCES ? CL_SOURCES : f->c.sources;
		for (uint32_t i = 0; i < count; i++)
			f->sources[i].context.mutex = f->c.all_wait ? &canvas->sources_mutex
								    : &f->core.data.sources_mutex;
		canvas->sources = &f->sources[0];
	}
}

typedef void *(*cl_create_fn)(const char *, struct obs_video_info *, uint32_t);
typedef void *(*cl_main_fn)(void);
typedef void (*cl_destroy_fn)(obs_canvas_t *);
typedef bool (*cl_reset_fn)(obs_canvas_t *, struct obs_video_info *);
typedef void *(*cl_save_fn)(obs_canvas_t *);
typedef void *(*cl_load_fn)(void *);

static bool cl_same(const char *a, const char *b)
{
	return strcmp(a, b) == 0;
}

static bool cl_walk_token(const char *at)
{
	return (at[0] == 'I' || at[0] == 'R') && at[1] == '(';
}

static size_t cl_token_end(const char *log, size_t at, size_t len)
{
	const char *semi = strchr(log + at, ';');
	return semi ? (size_t)(semi - log) + 1 : len;
}

/* The one intentional difference from the C destroy (#6439): the C released
 * each scene before reading the next list entry, which read freed memory
 * when a scene's release freed a listed group; the Rust destroy checks every
 * entry first and releases the collected scenes after the walk. The scenes
 * released and their order are unchanged, so the destroy probe rewrites the
 * original's log only: each contiguous run of scene checks I(n) and releases
 * R(n) gets its releases moved after the checks, each kind kept in order. The
 * candidate's log is compared as recorded, so a candidate that releases
 * inside the walk again fails the probe
 * (oracle_cl_mutant_destroy_release_in_walk). */
static void cl_hoist_releases(char *log)
{
	static _Thread_local char run[CL_LOG];
	size_t len = strlen(log);
	size_t at = 0;
	while (at < len) {
		if (!cl_walk_token(log + at)) {
			at = cl_token_end(log, at, len);
			continue;
		}
		size_t start = at;
		size_t end = at;
		while (end < len && cl_walk_token(log + end))
			end = cl_token_end(log, end, len);
		size_t out = 0;
		for (int pass = 0; pass < 2; pass++) {
			char kind = pass == 0 ? 'I' : 'R';
			for (size_t t = start; t < end;) {
				size_t next = cl_token_end(log, t, len);
				if (log[t] == kind) {
					memcpy(run + out, log + t, next - t);
					out += next - t;
				}
				t = next;
			}
		}
		memcpy(log + start, run, out);
		at = end;
	}
}

/* Runs `run` twice, arming an identical fixture each time, and compares the
 * call log and the observed state. `normalize`, when given, rewrites the
 * original's log only, so it names exactly the documented difference and the
 * candidate must match the rewritten log as recorded. */
static bool cl_probe(const struct cl_case *c, void (*run)(const struct cl_case *, uintptr_t), uintptr_t candidate,
		     uintptr_t original, void (*normalize)(char *))
{
	static _Thread_local char first[CL_LOG];
	static _Thread_local char second[CL_LOG];
	cl_arm(c);
	run(c, original);
	cl_observe();
	if (cl_f()->overflow)
		return false;
	memcpy(first, cl_f()->log, cl_f()->log_len + 1);
	cl_finish();
	cl_arm(c);
	run(c, candidate);
	cl_observe();
	if (cl_f()->overflow)
		return false;
	memcpy(second, cl_f()->log, cl_f()->log_len + 1);
	cl_finish();
	if (normalize)
		normalize(first);
	if (!cl_same(first, second)) {
		fprintf(stderr, "original: %s\ncandidate: %s\n", first, second);
		return false;
	}
	return true;
}

static void cl_run_public(const struct cl_case *c, uintptr_t candidate)
{
	cl_create_fn fn = (cl_create_fn)candidate;
	struct obs_video_info ovi;
	memset(&ovi, 0, sizeof(ovi));
	ovi.base_width = c->ovi_width;
	(void)fn(c->name, c->has_ovi ? &ovi : NULL, c->flags);
}

static void cl_run_private(const struct cl_case *c, uintptr_t candidate)
{
	cl_create_fn fn = (cl_create_fn)candidate;
	struct obs_video_info ovi;
	memset(&ovi, 0, sizeof(ovi));
	(void)fn(c->name, c->has_ovi ? &ovi : NULL, c->flags);
}

static void cl_run_main(const struct cl_case *c, uintptr_t candidate)
{
	cl_main_fn fn = (cl_main_fn)candidate;
	(void)c;
	(void)fn();
}

static void cl_run_destroy(const struct cl_case *c, uintptr_t candidate)
{
	cl_destroy_fn fn = (cl_destroy_fn)candidate;
	(void)c;
	cl_seed_canvas();
	fn(cl_f()->canvas);
}

static void cl_run_reset(const struct cl_case *c, uintptr_t candidate)
{
	cl_reset_fn fn = (cl_reset_fn)candidate;
	struct obs_video_info ovi;
	memset(&ovi, 0, sizeof(ovi));
	ovi.base_width = c->ovi_width;
	cl_seed_canvas();
	(void)fn(cl_f()->canvas, &ovi);
}

static void cl_run_save(const struct cl_case *c, uintptr_t candidate)
{
	cl_save_fn fn = (cl_save_fn)candidate;
	(void)c;
	cl_seed_canvas();
	(void)fn(cl_f()->canvas);
}

static void cl_run_load(const struct cl_case *c, uintptr_t candidate)
{
	cl_load_fn fn = (cl_load_fn)candidate;
	(void)c;
	(void)fn(CL_DATA);
}

bool oracle_cl_probe_public(cl_create_fn candidate, const struct cl_case *c);
bool oracle_cl_probe_public(cl_create_fn candidate, const struct cl_case *c)
{
	return cl_probe(c, cl_run_public, (uintptr_t)candidate, (uintptr_t)oracle_obs_canvas_create, NULL);
}

bool oracle_cl_probe_private(cl_create_fn candidate, const struct cl_case *c);
bool oracle_cl_probe_private(cl_create_fn candidate, const struct cl_case *c)
{
	return cl_probe(c, cl_run_private, (uintptr_t)candidate, (uintptr_t)oracle_obs_canvas_create_private, NULL);
}

bool oracle_cl_probe_main(cl_main_fn candidate, const struct cl_case *c);
bool oracle_cl_probe_main(cl_main_fn candidate, const struct cl_case *c)
{
	return cl_probe(c, cl_run_main, (uintptr_t)candidate, (uintptr_t)oracle_obs_create_main_canvas, NULL);
}

bool oracle_cl_probe_destroy(cl_destroy_fn candidate, const struct cl_case *c);
bool oracle_cl_probe_destroy(cl_destroy_fn candidate, const struct cl_case *c)
{
	return cl_probe(c, cl_run_destroy, (uintptr_t)candidate, (uintptr_t)oracle_obs_canvas_destroy,
			cl_hoist_releases);
}

bool oracle_cl_probe_reset(cl_reset_fn candidate, const struct cl_case *c);
bool oracle_cl_probe_reset(cl_reset_fn candidate, const struct cl_case *c)
{
	return cl_probe(c, cl_run_reset, (uintptr_t)candidate, (uintptr_t)oracle_obs_canvas_reset_video_internal, NULL);
}

bool oracle_cl_probe_save(cl_save_fn candidate, const struct cl_case *c);
bool oracle_cl_probe_save(cl_save_fn candidate, const struct cl_case *c)
{
	return cl_probe(c, cl_run_save, (uintptr_t)candidate, (uintptr_t)oracle_obs_save_canvas, NULL);
}

bool oracle_cl_probe_load(cl_load_fn candidate, const struct cl_case *c);
bool oracle_cl_probe_load(cl_load_fn candidate, const struct cl_case *c)
{
	return cl_probe(c, cl_run_load, (uintptr_t)candidate, (uintptr_t)oracle_obs_load_canvas, NULL);
}

/* --- mutants over the same adapters --- */

void *oracle_cl_mutant_create_no_signal(const char *name, struct obs_video_info *ovi, uint32_t flags);
void *oracle_cl_mutant_create_no_signal(const char *name, struct obs_video_info *ovi, uint32_t flags)
{
	uint32_t masked = obs_canvas_rules_public_flags(flags);
	obs_canvas_t *canvas = obs_canvas_lifecycle_alloc();
	obs_canvas_lifecycle_set_flags(canvas, masked);
	if (!obs_canvas_lifecycle_context_init(canvas, name, NULL, false)) {
		obs_canvas_lifecycle_free(canvas);
		return NULL;
	}
	if (!obs_canvas_lifecycle_add_signals(canvas) || !obs_canvas_lifecycle_init_mutex(canvas)) {
		obs_canvas_lifecycle_context_free(canvas);
		obs_canvas_lifecycle_free(canvas);
		return NULL;
	}
	obs_canvas_lifecycle_view_init(canvas, obs_canvas_rules_main_view(masked));
	obs_canvas_lifecycle_init_control(canvas);
	if (ovi) {
		obs_canvas_lifecycle_store_info(canvas, ovi);
		obs_canvas_lifecycle_create_mix(canvas);
	}
	obs_canvas_lifecycle_insert_uuid(canvas);
	if (obs_canvas_rules_public(false))
		obs_canvas_lifecycle_insert_name(canvas);
	obs_canvas_lifecycle_log_created(canvas, false);
	return canvas;
}

void oracle_cl_mutant_destroy_no_scene_release(obs_canvas_t *canvas);
void oracle_cl_mutant_destroy_no_scene_release(obs_canvas_t *canvas)
{
	obs_canvas_lifecycle_signal_destroy(canvas);
	obs_canvas_lifecycle_clear_mix(canvas);
	void *source;
	while ((source = obs_canvas_lifecycle_take_source(canvas)) != NULL) {
		if (obs_canvas_lifecycle_source_waits_on_canvas(source, canvas))
			obs_canvas_lifecycle_source_wait_on_global(source);
	}
	obs_canvas_lifecycle_remove_uuid(canvas);
	if (obs_canvas_rules_public(obs_canvas_lifecycle_is_private(canvas)))
		obs_canvas_lifecycle_remove_name(canvas);
	obs_canvas_lifecycle_log_destroyed(canvas);
	obs_canvas_lifecycle_destroy_mutex(canvas);
	obs_canvas_lifecycle_context_free(canvas);
	obs_canvas_lifecycle_view_free(canvas);
	obs_canvas_lifecycle_free(canvas);
}

/* The C destroy itself, as a candidate: it releases each scene inside the walk,
 * the order #6439 removed, so the destroy probe must reject it. */
void oracle_cl_mutant_destroy_release_in_walk(obs_canvas_t *canvas);
void oracle_cl_mutant_destroy_release_in_walk(obs_canvas_t *canvas)
{
	oracle_obs_canvas_destroy(canvas);
}

bool oracle_cl_mutant_reset_signal_first(obs_canvas_t *canvas, struct obs_video_info *ovi);
bool oracle_cl_mutant_reset_signal_first(obs_canvas_t *canvas, struct obs_video_info *ovi)
{
	obs_canvas_lifecycle_clear_mix(canvas);
	obs_canvas_lifecycle_store_info(canvas, ovi);
	obs_canvas_lifecycle_signal_video_reset(canvas);
	obs_canvas_lifecycle_create_mix(canvas);
	return obs_canvas_lifecycle_has_mix(canvas);
}

void *oracle_cl_mutant_save_key_order(obs_canvas_t *canvas);
void *oracle_cl_mutant_save_key_order(obs_canvas_t *canvas)
{
	if (!obs_canvas_rules_saves(canvas->flags))
		return NULL;
	obs_data_t *data = obs_canvas_lifecycle_data_create();
	if (!data)
		return NULL;
	obs_canvas_lifecycle_save_name(canvas, data);
	obs_canvas_lifecycle_save_private(canvas, data);
	obs_canvas_lifecycle_save_uuid(canvas, data);
	obs_canvas_lifecycle_save_flags(canvas, data);
	return data;
}

void *oracle_cl_mutant_load_no_truncation(void *data);
void *oracle_cl_mutant_load_no_truncation(void *data)
{
	(void)data;
	const char *name = obs_canvas_lifecycle_load_name(NULL);
	const char *uuid = obs_canvas_lifecycle_load_uuid(NULL);
	bool private = obs_canvas_lifecycle_load_private(NULL);
	long long value = obs_canvas_lifecycle_load_flags(NULL);
	(void)uuid;
	(void)private;
	uint32_t flags = obs_canvas_rules_public_flags((uint32_t)((unsigned long long)value >> 32));
	return oracle_obs_canvas_create(name, NULL, flags);
}
