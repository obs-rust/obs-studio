/* Tier 3: the unchanged extracted obs_source_create_internal()
 * (libobs/obs-source-create-internal.c.h, through its wrapper
 * obs_source_create_internal_entry()) over the real private layouts, and
 * the production field adapters the Rust shim calls
 * (obs-source-create-internal-fields.c.h, defined once, here).
 *
 * The core global is a per-thread stand-in core, so the main canvas is the
 * fixture's. Both sides reach the same recording stand-ins for bzalloc(),
 * bstrdup(), blog(), get_source_info(), obs_source_init_context(),
 * obs_source_get_module(), obs_source_create_internal_init(),
 * obs_source_init_audio_hotkeys(), obs_source_create_internal_finalize(),
 * the two signal helpers, obs_source_destroy() and the registered type's
 * get_defaults, get_defaults2 and create, so the log of calls compares
 * exactly. A stand-in call can rewrite the main canvas, the source's output
 * flags and the registered type's create, which the C reads after it. The
 * new source's and the registered type's bytes come back with every
 * pointer into the fixture written as a fixed number. The real calls run
 * through the real core in test_source_create_internal_state. */
#define _NO_CRT_STDIO_INLINE
#include <stdarg.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define SCI_LOG 2048

struct sci_fixture {
	struct obs_core core;
	struct obs_source source;
	struct obs_source_info info;
	char id[32];
	char unversioned_id[32];
	char name[32];
	char uuid[40];
	char dup[2][32];
	int dups;
	char settings_sentinel;
	char hotkey_sentinel;
	char context_settings_sentinel;
	char module_sentinel;
	char data_sentinel;
	char type_data_sentinel;
	char main_sentinel;
	char other_sentinel;
	char alt_sentinel;
	bool context_ok;
	bool init_ok;
	bool create_data;
	uint32_t create_flags;
	uint32_t create_default_flags;
	long clobber_at;
	int clobber_main;
	uint32_t clobber_output_flags;
	bool clobber_create;
	long calls;
	char log[SCI_LOG];
	size_t log_len;
	bool overflow;
};

/* Per thread: the Rust test harness runs cases on several threads. */
static _Thread_local struct sci_fixture *sci_current;
static _Thread_local struct obs_core *sci_obs;

static void sci_put(const char *text)
{
	struct sci_fixture *f = sci_current;
	size_t len = strlen(text);
	if (f->log_len + len >= SCI_LOG) {
		f->overflow = true;
		return;
	}
	memcpy(f->log + f->log_len, text, len + 1);
	f->log_len += len;
}

static void sci_put_uint(uint64_t value)
{
	char digits[24];
	size_t at = sizeof(digits) - 1;
	digits[at] = '\0';
	do {
		digits[--at] = (char)('0' + value % 10);
		value /= 10;
	} while (value);
	sci_put(digits + at);
}

/* The name of one of the fixture's objects, or "?". */
static const char *sci_name(const void *pointer)
{
	struct sci_fixture *f = sci_current;
	if (pointer == NULL)
		return "null";
	/* The context is the source's first member: one address. */
	if (pointer == &f->source || pointer == &f->source.context)
		return "source";
	if (pointer == f->id)
		return "id";
	if (pointer == f->unversioned_id)
		return "unversioned_id";
	if (pointer == f->name)
		return "name";
	if (pointer == f->uuid)
		return "uuid";
	if (pointer == f->dup[0])
		return "dup0";
	if (pointer == f->dup[1])
		return "dup1";
	if (pointer == &f->settings_sentinel)
		return "settings";
	if (pointer == &f->hotkey_sentinel)
		return "hotkeys";
	if (pointer == &f->context_settings_sentinel)
		return "context_settings";
	if (pointer == &f->type_data_sentinel)
		return "type_data";
	if (pointer == &f->main_sentinel)
		return "main";
	if (pointer == &f->other_sentinel)
		return "other";
	if (pointer == &f->alt_sentinel)
		return "alt";
	return "?";
}

static void sci_get_defaults(obs_data_t *settings);
static void sci_get_defaults2(void *type_data, obs_data_t *settings);
static void *sci_create(obs_data_t *settings, obs_source_t *source);

/* Counts the call and rewrites the main canvas, the source's output flags
 * and the registered type's create after the chosen one. */
static void sci_after(void)
{
	struct sci_fixture *f = sci_current;
	if (f->calls++ == f->clobber_at) {
		f->core.data.main_canvas = f->clobber_main == 0   ? NULL
					   : f->clobber_main == 1 ? (struct obs_canvas *)&f->main_sentinel
								  : (struct obs_canvas *)&f->alt_sentinel;
		f->source.info.output_flags = f->clobber_output_flags;
		f->info.create = f->clobber_create ? sci_create : NULL;
		sci_put("!;");
	}
}

static void sci_call(const char *name, const void *a, const void *b, const void *c)
{
	sci_put(name);
	sci_put("(");
	sci_put(sci_name(a));
	if (b) {
		sci_put(",");
		sci_put(sci_name(b));
	}
	if (c) {
		sci_put(",");
		sci_put(sci_name(c));
	}
	sci_put(");");
}

static void *sci_bzalloc(size_t size)
{
	struct sci_fixture *f = sci_current;
	sci_put("A(");
	sci_put(size == sizeof(f->source) ? "source_size" : "?");
	sci_put(");");
	memset(&f->source, 0, sizeof(f->source));
	sci_after();
	return &f->source;
}

static char *sci_bstrdup(const char *str)
{
	struct sci_fixture *f = sci_current;
	sci_call("D", str, NULL, NULL);
	char *copy = f->dups < 2 ? f->dup[f->dups++] : NULL;
	if (copy && str) {
		size_t len = strlen(str);
		if (len >= sizeof(f->dup[0]))
			len = sizeof(f->dup[0]) - 1;
		memcpy(copy, str, len);
		copy[len] = '\0';
	}
	sci_after();
	return copy;
}

/* The level, the format and each %s argument by name. */
static void sci_blog(int level, const char *format, ...)
{
	va_list args;
	sci_put("B");
	sci_put_uint((uint64_t)level);
	sci_put(":");
	sci_put(format);
	va_start(args, format);
	for (const char *at = strchr(format, '%'); at; at = strchr(at + 2, '%')) {
		if (at[1] != 's')
			break;
		const char *arg = va_arg(args, const char *);
		sci_put("|");
		/* The privacy prefix is a literal. */
		if (arg && (strcmp(arg, "private ") == 0 || strcmp(arg, "") == 0))
			sci_put(*arg ? "'private '" : "''");
		else
			sci_put(sci_name(arg));
	}
	va_end(args);
	sci_put(";");
	sci_after();
}

static struct obs_source_info *sci_get_source_info(const char *id)
{
	struct sci_fixture *f = sci_current;
	sci_call("G", id, NULL, NULL);
	sci_after();
	return f->info.id ? &f->info : NULL;
}

static bool sci_init_context(struct obs_source *source, obs_data_t *settings, const char *name, const char *uuid,
			     obs_data_t *hotkey_data, bool private)
{
	struct sci_fixture *f = sci_current;
	sci_call("C", source, settings, name);
	sci_call("c", uuid, hotkey_data, NULL);
	sci_put(private ? "P;" : "p;");
	/* As the real one: the context keeps settings. */
	source->context.settings = (obs_data_t *)&f->context_settings_sentinel;
	source->context.private = private;
	sci_after();
	return f->context_ok;
}

static obs_module_t *sci_get_module(const char *id)
{
	struct sci_fixture *f = sci_current;
	sci_call("M", id, NULL, NULL);
	sci_after();
	return (obs_module_t *)&f->module_sentinel;
}

static void sci_get_defaults(obs_data_t *settings)
{
	sci_call("Gd", settings, NULL, NULL);
	sci_after();
}

static void sci_get_defaults2(void *type_data, obs_data_t *settings)
{
	sci_call("Gd2", type_data, settings, NULL);
	sci_after();
}

static void *sci_create(obs_data_t *settings, obs_source_t *source)
{
	struct sci_fixture *f = sci_current;
	sci_call("K", settings, source, NULL);
	sci_put(source->enabled ? "e" : "-");
	sci_put_uint(source->flags);
	sci_put(";");
	if (f->create_flags)
		source->flags = f->create_flags;
	if (f->create_default_flags)
		source->default_flags = f->create_default_flags;
	/* Anything create leaves is the source's: the clear comes after it. */
	source->audio_is_duplicated = true;
	sci_after();
	return f->create_data ? &f->data_sentinel : NULL;
}

static bool sci_init(struct obs_source *source)
{
	struct sci_fixture *f = sci_current;
	sci_call("I", source, NULL, NULL);
	sci_after();
	return f->init_ok;
}

static void sci_audio_hotkeys(struct obs_source *source)
{
	sci_call("H", source, NULL, NULL);
	/* As the real one, for a source with no audio. */
	source->mute_unmute_key = 7;
	sci_after();
}

static void sci_finalize(struct obs_source *source, obs_canvas_t *canvas)
{
	sci_call("F", source, canvas, NULL);
	sci_after();
}

static void sci_dosignal(struct obs_source *source, const char *signal_obs, const char *signal_source)
{
	sci_call("S", source, NULL, NULL);
	sci_put(signal_obs ? signal_obs : "null");
	sci_put(signal_source ? signal_source : "/null");
	sci_put(";");
	sci_after();
}

static void sci_dosignal_canvas(struct obs_source *source, struct obs_canvas *canvas, const char *signal_obs,
				const char *signal_source)
{
	sci_call("Sc", source, canvas, NULL);
	sci_put(signal_obs ? signal_obs : "null");
	sci_put(signal_source ? signal_source : "/null");
	sci_put(";");
	sci_after();
}

static void sci_destroy(struct obs_source *source)
{
	sci_call("X", source, NULL, NULL);
	sci_after();
}

#define obs sci_obs
#define bzalloc sci_bzalloc
#define bstrdup sci_bstrdup
#define blog sci_blog
#define get_source_info sci_get_source_info
#define obs_source_init_context sci_init_context
#define obs_source_get_module sci_get_module
#define obs_source_create_internal_init sci_init
#define obs_source_init_audio_hotkeys sci_audio_hotkeys
#define obs_source_create_internal_finalize sci_finalize
#define obs_source_dosignal sci_dosignal
#define obs_source_dosignal_canvas sci_dosignal_canvas
#define obs_source_destroy sci_destroy
#define obs_source_create_internal_entry oracle_obs_source_create_internal_entry
#include "source-create-internal.inc"
#undef obs_source_create_internal_entry
#include "source_create_internal_fields.inc"
#undef obs
#undef bzalloc
#undef bstrdup
#undef blog
#undef get_source_info
#undef obs_source_init_context
#undef obs_source_get_module
#undef obs_source_create_internal_init
#undef obs_source_init_audio_hotkeys
#undef obs_source_create_internal_finalize
#undef obs_source_dosignal
#undef obs_source_dosignal_canvas
#undef obs_source_destroy

/* Every pointer-sized word of `bytes` that points into the fixture written
 * as a fixed number (its offset with the top bit set). */
static void sci_normalize(const struct sci_fixture *f, uint8_t *bytes, size_t size)
{
	uintptr_t low = (uintptr_t)f;
	uintptr_t high = low + sizeof(*f);
	for (size_t at = 0; at + sizeof(uintptr_t) <= size; at += sizeof(uintptr_t)) {
		uintptr_t word;
		memcpy(&word, bytes + at, sizeof(word));
		if (word >= low && word < high) {
			word = (word - low) | ((uintptr_t)1 << (sizeof(uintptr_t) * 8 - 1));
			memcpy(bytes + at, &word, sizeof(word));
		}
	}
}

typedef obs_source_t *(*sci_entry_fn)(const char *id, const char *name, const char *uuid, obs_data_t *settings,
				      obs_data_t *hotkey_data, bool private, uint32_t last_obs_ver,
				      obs_canvas_t *canvas);

size_t oracle_sci_source_size(void);
size_t oracle_sci_source_size(void)
{
	return sizeof(struct obs_source);
}

size_t oracle_sci_info_size(void);
size_t oracle_sci_info_size(void)
{
	return sizeof(struct obs_source_info);
}

/* The case: `known` registers a type of `info_type` with `output_flags`,
 * `defaults` (bit 0 get_defaults, bit 1 get_defaults2) and `has_create`;
 * create returns data when `create_data` and sets the flags and default
 * flags to `create_flags` and `create_default_flags` when non-zero.
 * `context_ok` and `init_ok` answer the two steps. `canvas` is NULL (0),
 * the main canvas (1) or another one (2); the core's main canvas is NULL
 * when `main_null`. After the stand-in call `clobber_at` (from 0) the main
 * canvas becomes NULL (0), the main canvas (1) or another one (2), the
 * source's output flags `clobber_output_flags` and the type's create there
 * or not (`clobber_create`). */
struct sci_case {
	uint8_t noise;
	bool known;
	uint32_t info_type;
	uint32_t output_flags;
	uint32_t defaults;
	bool has_create;
	bool create_data;
	uint32_t create_flags;
	uint32_t create_default_flags;
	bool context_ok;
	bool init_ok;
	bool private;
	uint32_t last_obs_ver;
	int canvas;
	bool main_null;
	long clobber_at;
	int clobber_main;
	uint32_t clobber_output_flags;
	bool clobber_create;
};

/* One obs_source_create_internal() on the case; NULL runs the original C.
 * Writes the log, the result's name ("source" or "null"), and the
 * normalized bytes of the source and of the registered type; false when a
 * buffer overflowed. */
bool oracle_sci_run(sci_entry_fn fn, const struct sci_case *c, char *log, size_t log_size, char *result,
		    size_t result_size, uint8_t *source_bytes, size_t source_size, uint8_t *info_bytes,
		    size_t info_size);
bool oracle_sci_run(sci_entry_fn fn, const struct sci_case *c, char *log, size_t log_size, char *result,
		    size_t result_size, uint8_t *source_bytes, size_t source_size, uint8_t *info_bytes,
		    size_t info_size)
{
	struct sci_fixture *f = malloc(sizeof(*f));
	if (!f || source_size != sizeof(f->source) || info_size != sizeof(f->info) || result_size < 8) {
		free(f);
		return false;
	}
	memset(f, c->noise, sizeof(*f));
	memcpy(f->id, "sci_id", sizeof("sci_id"));
	memcpy(f->unversioned_id, "sci_unversioned", sizeof("sci_unversioned"));
	memcpy(f->name, "sci_name", sizeof("sci_name"));
	memcpy(f->uuid, "sci_uuid", sizeof("sci_uuid"));
	f->dups = 0;
	f->info.id = c->known ? f->id : NULL;
	f->info.unversioned_id = f->unversioned_id;
	f->info.type = (enum obs_source_type)c->info_type;
	f->info.output_flags = c->output_flags;
	f->info.get_defaults = (c->defaults & 1) ? sci_get_defaults : NULL;
	f->info.get_defaults2 = (c->defaults & 2) ? sci_get_defaults2 : NULL;
	f->info.type_data = &f->type_data_sentinel;
	f->info.create = c->has_create ? sci_create : NULL;
	f->context_ok = c->context_ok;
	f->init_ok = c->init_ok;
	f->create_data = c->create_data;
	f->create_flags = c->create_flags;
	f->create_default_flags = c->create_default_flags;
	f->core.data.main_canvas = c->main_null ? NULL : (struct obs_canvas *)&f->main_sentinel;
	f->clobber_at = c->clobber_at;
	f->clobber_main = c->clobber_main;
	f->clobber_output_flags = c->clobber_output_flags;
	f->clobber_create = c->clobber_create;
	f->calls = 0;
	f->log[0] = '\0';
	f->log_len = 0;
	f->overflow = false;
	sci_current = f;
	sci_obs = &f->core;

	obs_canvas_t *canvas = c->canvas == 0   ? NULL
			       : c->canvas == 1 ? (obs_canvas_t *)&f->main_sentinel
						: (obs_canvas_t *)&f->other_sentinel;
	obs_data_t *settings = (obs_data_t *)&f->settings_sentinel;
	obs_data_t *hotkeys = (obs_data_t *)&f->hotkey_sentinel;
	obs_source_t *out = fn ? fn(f->id, f->name, f->uuid, settings, hotkeys, c->private, c->last_obs_ver, canvas)
			       : oracle_obs_source_create_internal_entry(f->id, f->name, f->uuid, settings, hotkeys,
									 c->private, c->last_obs_ver, canvas);
	const char *name = sci_name(out);
	memcpy(result, name, strlen(name) + 1);

	sci_current = NULL;
	sci_obs = NULL;
	memcpy(source_bytes, &f->source, sizeof(f->source));
	memcpy(info_bytes, &f->info, sizeof(f->info));
	sci_normalize(f, source_bytes, sizeof(f->source));
	sci_normalize(f, info_bytes, sizeof(f->info));

	bool ok = !f->overflow && f->log_len < log_size;
	if (ok)
		memcpy(log, f->log, f->log_len + 1);
	free(f);
	return ok;
}
