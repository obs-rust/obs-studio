/* Original obs_open_module() (#6365) and the real-header adapters of
 * obs-module-open-fields.c.h on one recording fixture. Under cargo test these
 * adapters are the only definitions of their real names, so the Rust shim
 * reaches this fixture.
 *
 * `obs` is the fixture's own zeroed core (or NULL), with a locale and an
 * optional existing enabled list head. obs_host_skip_module, os_dlopen and
 * os_dlsym are stand-ins: the library "opens" when the case says so, and each
 * export the case's mask names resolves to the fixture's own callback, which
 * records its call (obs_module_ver returns the case's version).
 * get_module_extension, obs_module_load_metadata and blog record too, and
 * LIBOBS_API_VER is the case's. The trace, the code, the draft as
 * obs_module_load_metadata sees it and the stored module (every path, its
 * file offset, the callbacks, the load state, the links and the empty
 * registration lists) are compared. The original's module-name and load-rule
 * helpers are the original C (oracle/module_names.c, oracle/module_load_rules.c);
 * the shim's are their Rust ports. The fixture releases the stored module, so
 * nothing leaks.
 *
 * Excluded: a real library on disk and the real metadata loader, which stay in
 * unchanged Tier 2 (test_core_module_load, test_module_load_steps and every
 * test that opens a module stub). */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define MOPEN_THREAD_LOCAL __declspec(thread)
#else
#define MOPEN_THREAD_LOCAL _Thread_local
#endif

#define MOPEN_EXPORTS 11
#define MOPEN_STR_MAX 64
#define MOPEN_TRACE_MAX 1024

struct mopen_case {
	uint8_t null_out;
	uint8_t null_path;
	uint8_t null_data;
	uint8_t null_core;
	uint8_t skip;
	uint8_t opens;
	uint8_t has_head;
	uint8_t _pad;
	uint16_t exports;
	uint16_t _pad2;
	uint32_t ver;
	uint32_t api;
	char path[MOPEN_STR_MAX];
	char data[MOPEN_STR_MAX];
};

struct mopen_module_view {
	uint8_t present;
	uint8_t library_is_handle;
	uint8_t next_is_head;
	uint8_t lists_empty;
	uint8_t bin_null;
	uint8_t data_null;
	uint8_t file_in_bin;
	uint8_t bin_distinct;
	uint8_t data_distinct;
	uint8_t metadata_null;
	uint16_t callbacks;
	int load_state;
	uint32_t file_offset;
	char bin_path[MOPEN_STR_MAX];
	char mod_name[MOPEN_STR_MAX];
	char data_path[MOPEN_STR_MAX];
};

struct mopen_result {
	int code;
	uint8_t out_written;
	uint8_t head_is_out;
	uint8_t head_unchanged;
	uint8_t _pad;
	struct mopen_module_view draft;
	struct mopen_module_view stored;
	char trace[MOPEN_TRACE_MAX];
};

struct mopen_fixture {
	const struct mopen_case *c;
	struct mopen_result *out;
	struct obs_core *core;
	obs_module_t **slot;
	const char *path;
	const char *data;
	size_t trace_len;
	int handle;
};

static MOPEN_THREAD_LOCAL struct mopen_fixture *mopen_current;
static MOPEN_THREAD_LOCAL struct obs_core *mopen_core;

static void mopen_event(char value)
{
	struct mopen_fixture *f = mopen_current;
	if (f && f->trace_len + 1 < MOPEN_TRACE_MAX) {
		f->out->trace[f->trace_len++] = value;
		f->out->trace[f->trace_len] = '\0';
	}
}

static void mopen_events(const char *text)
{
	for (; *text; text++)
		mopen_event(*text);
}

static void mopen_copy(char *out, const char *text)
{
	if (!text) {
		out[0] = '\0';
		return;
	}
	size_t n = strlen(text);
	if (n >= MOPEN_STR_MAX)
		n = MOPEN_STR_MAX - 1;
	memcpy(out, text, n);
	out[n] = '\0';
}

static bool mopen_load(void)
{
	mopen_event('!');
	return true;
}
static void mopen_unload(void)
{
	mopen_event('!');
}
static void mopen_post_load(void)
{
	mopen_event('!');
}
static void mopen_set_locale(const char *locale)
{
	mopen_event(mopen_core && locale == mopen_core->locale ? 'L' : 'l');
}
static void mopen_free_locale(void)
{
	mopen_event('!');
}
static uint32_t mopen_ver(void)
{
	mopen_event('V');
	return mopen_current ? mopen_current->c->ver : 0;
}
static void mopen_set_pointer(obs_module_t *module)
{
	struct mopen_fixture *f = mopen_current;
	mopen_event(f && f->slot && module == *f->slot ? 'P' : 'p');
	/* Whether the module is already the list head. */
	mopen_event(mopen_core && mopen_core->first_module == module ? 'h' : '-');
}
static const char *mopen_name(void)
{
	mopen_event('!');
	return NULL;
}
static const char *mopen_description(void)
{
	mopen_event('!');
	return NULL;
}
static const char *mopen_author(void)
{
	mopen_event('!');
	return NULL;
}
static bool mopen_get_string(const char *lookup, const char **translated)
{
	UNUSED_PARAMETER(lookup);
	UNUSED_PARAMETER(translated);
	mopen_event('!');
	return false;
}

static const char *const mopen_names[MOPEN_EXPORTS] = {
	"obs_module_load",        "obs_module_set_pointer", "obs_module_ver",         "obs_module_unload",
	"obs_module_post_load",   "obs_module_set_locale",  "obs_module_free_locale", "obs_module_name",
	"obs_module_description", "obs_module_author",      "obs_module_get_string",
};

/* The fixture's callbacks as os_dlsym returns them, through a union as the
 * C converts them back (#2623). */
static void *mopen_symbol(size_t i)
{
	union {
		void *obj;
		bool (*load)(void);
		void (*v)(void);
		void (*set_locale)(const char *);
		uint32_t (*ver)(void);
		void (*set_pointer)(obs_module_t *);
		const char *(*text)(void);
		bool (*get_string)(const char *, const char **);
	} sym;
	sym.obj = NULL;
	switch (i) {
	case 0:
		sym.load = mopen_load;
		break;
	case 1:
		sym.set_pointer = mopen_set_pointer;
		break;
	case 2:
		sym.ver = mopen_ver;
		break;
	case 3:
		sym.v = mopen_unload;
		break;
	case 4:
		sym.v = mopen_post_load;
		break;
	case 5:
		sym.set_locale = mopen_set_locale;
		break;
	case 6:
		sym.v = mopen_free_locale;
		break;
	case 7:
		sym.text = mopen_name;
		break;
	case 8:
		sym.text = mopen_description;
		break;
	case 9:
		sym.text = mopen_author;
		break;
	case 10:
		sym.get_string = mopen_get_string;
		break;
	default:
		break;
	}
	return sym.obj;
}

static uint16_t mopen_callbacks(const struct obs_module *mod)
{
	union {
		void *obj;
		bool (*load)(void);
		void (*v)(void);
		void (*set_locale)(const char *);
		uint32_t (*ver)(void);
		void (*set_pointer)(obs_module_t *);
		const char *(*text)(void);
		bool (*get_string)(const char *, const char **);
	} sym;
	uint16_t mask = 0;
	for (size_t i = 0; i < MOPEN_EXPORTS; i++) {
		sym.obj = NULL;
		switch (i) {
		case 0:
			sym.load = mod->load;
			break;
		case 1:
			sym.set_pointer = mod->set_pointer;
			break;
		case 2:
			sym.ver = mod->ver;
			break;
		case 3:
			sym.v = mod->unload;
			break;
		case 4:
			sym.v = mod->post_load;
			break;
		case 5:
			sym.set_locale = mod->set_locale;
			break;
		case 6:
			sym.v = mod->free_locale;
			break;
		case 7:
			sym.text = mod->name;
			break;
		case 8:
			sym.text = mod->description;
			break;
		case 9:
			sym.text = mod->author;
			break;
		case 10:
			sym.get_string = mod->get_string;
			break;
		default:
			break;
		}
		if (sym.obj && sym.obj == mopen_symbol(i))
			mask |= (uint16_t)(1u << i);
		else if (sym.obj)
			mask |= 0x8000;
	}
	return mask;
}

static void mopen_view(struct mopen_module_view *view, const struct obs_module *mod)
{
	struct mopen_fixture *f = mopen_current;
	view->present = 1;
	view->library_is_handle = mod->module == (void *)&f->handle;
	view->next_is_head = mod->next == (f->core ? f->core->first_module : NULL);
	view->lists_empty = !mod->sources.array && !mod->sources.num && !mod->sources.capacity && !mod->outputs.array &&
			    !mod->outputs.num && !mod->outputs.capacity && !mod->encoders.array && !mod->encoders.num &&
			    !mod->encoders.capacity && !mod->services.array && !mod->services.num &&
			    !mod->services.capacity;
	view->bin_null = mod->bin_path == NULL;
	view->data_null = mod->data_path == NULL;
	view->file_in_bin = mod->bin_path && mod->file && mod->file >= mod->bin_path &&
			    mod->file <= mod->bin_path + strlen(mod->bin_path);
	view->file_offset = view->file_in_bin ? (uint32_t)(mod->file - mod->bin_path) : UINT32_MAX;
	view->bin_distinct = mod->bin_path != f->path;
	view->data_distinct = mod->data_path != f->data;
	view->metadata_null = mod->metadata == NULL;
	view->callbacks = mopen_callbacks(mod);
	view->load_state = (int)mod->load_state;
	mopen_copy(view->bin_path, mod->bin_path);
	mopen_copy(view->mod_name, mod->mod_name);
	mopen_copy(view->data_path, mod->data_path);
}

bool mopen_skip(const char *path);
bool mopen_skip(const char *path)
{
	struct mopen_fixture *f = mopen_current;
	mopen_event(path == f->path ? 'S' : 's');
	return f->c->skip != 0;
}

void *mopen_dlopen(const char *path);
void *mopen_dlopen(const char *path)
{
	struct mopen_fixture *f = mopen_current;
	mopen_event(path == f->path ? 'O' : 'o');
	return f->c->opens ? (void *)&f->handle : NULL;
}

void *mopen_dlsym(void *module, const char *name);
void *mopen_dlsym(void *module, const char *name)
{
	struct mopen_fixture *f = mopen_current;
	if (module != (void *)&f->handle)
		mopen_event('#');
	for (size_t i = 0; i < MOPEN_EXPORTS; i++) {
		if (strcmp(name, mopen_names[i]) == 0) {
			mopen_event((char)('a' + i));
			return (f->c->exports & (1u << i)) ? mopen_symbol(i) : NULL;
		}
	}
	mopen_event('?');
	return NULL;
}

const char *mopen_extension(void);
const char *mopen_extension(void)
{
	mopen_event('E');
	return ".so";
}

void mopen_load_metadata(struct obs_module *mod);
void mopen_load_metadata(struct obs_module *mod)
{
	mopen_event('M');
	mopen_view(&mopen_current->out->draft, mod);
}

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
void oracle_module_open_blog(int level, const char *format, ...);
#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
void oracle_module_open_blog(int level, const char *format, ...)
{
	char text[256];
	va_list args;
	va_start(args, format);
	vsnprintf(text, sizeof(text), format, args);
	va_end(args);
	mopen_event('[');
	mopen_event((char)('0' + level / 100));
	mopen_events(text);
	mopen_event(']');
}

static uint32_t mopen_api(void)
{
	return mopen_current ? mopen_current->c->api : 0;
}

bool oracle_obs_module_load_rules_arg_missing(bool present);
bool oracle_obs_module_load_rules_export_missing(bool found);
uint32_t oracle_obs_module_load_rules_version_word(uint32_t ver);
bool oracle_obs_module_load_rules_version_ok(uint32_t ver_word, uint32_t api_ver);
const char *oracle_obs_module_names_file_name(const char *path);
char *oracle_obs_module_names_module_name(const char *file, const char *ext);

int oracle_obs_open_module(obs_module_t **module, const char *path, const char *data_path);

static inline char *mopen_get_module_name(const char *file)
{
	return oracle_obs_module_names_module_name(file, mopen_extension());
}

#undef LIBOBS_API_VER
#define LIBOBS_API_VER mopen_api()
#define obs mopen_core
#define os_dlopen mopen_dlopen
#define os_dlsym mopen_dlsym
#define obs_host_skip_module mopen_skip
#define obs_module_load_metadata mopen_load_metadata
#define get_module_extension mopen_extension

#define blog oracle_module_open_blog
#define get_module_name mopen_get_module_name
#define obs_module_load_rules_arg_missing oracle_obs_module_load_rules_arg_missing
#define obs_module_load_rules_export_missing oracle_obs_module_load_rules_export_missing
#define obs_module_load_rules_version_word oracle_obs_module_load_rules_version_word
#define obs_module_load_rules_version_ok oracle_obs_module_load_rules_version_ok
#define obs_module_names_file_name oracle_obs_module_names_file_name
#define obs_open_module oracle_obs_open_module
#include "module-open.inc"
#undef obs_open_module
#undef obs_module_names_file_name
#undef obs_module_load_rules_version_ok
#undef obs_module_load_rules_version_word
#undef obs_module_load_rules_export_missing
#undef obs_module_load_rules_arg_missing
#undef get_module_name
#undef blog

#include "module-open-fields.inc"
#undef get_module_extension
#undef obs_module_load_metadata
#undef obs_host_skip_module
#undef os_dlsym
#undef os_dlopen
#undef obs
#undef LIBOBS_API_VER

typedef int (*mopen_fn)(obs_module_t **module, const char *path, const char *data_path);

/* Runs `candidate` (the original for NULL) on the case and reports the code,
 * the trace, the draft as obs_module_load_metadata saw it and the stored
 * module, then releases the stored module and the core. */
bool oracle_module_open_run(mopen_fn candidate, const struct mopen_case *c, struct mopen_result *out);
bool oracle_module_open_run(mopen_fn candidate, const struct mopen_case *c, struct mopen_result *out)
{
	if (!c || !out || c->exports >= (1u << MOPEN_EXPORTS) || !memchr(c->path, '\0', MOPEN_STR_MAX) ||
	    !memchr(c->data, '\0', MOPEN_STR_MAX))
		return false;

	struct mopen_fixture *f = calloc(1, sizeof(*f));
	struct obs_core *core = c->null_core ? NULL : calloc(1, sizeof(*core));
	struct obs_module *head = c->has_head ? calloc(1, sizeof(*head)) : NULL;
	if (!f || (!c->null_core && !core) || (c->has_head && !head)) {
		free(f);
		free(core);
		free(head);
		return false;
	}
	memset(out, 0, sizeof(*out));
	char locale[] = "xx-XX";
	if (core) {
		core->locale = locale;
		core->first_module = head;
	}

	obs_module_t *stored = NULL;
	f->c = c;
	f->out = out;
	f->core = core;
	f->slot = c->null_out ? NULL : &stored;
	f->path = c->null_path ? NULL : c->path;
	f->data = c->null_data ? NULL : c->data;

	mopen_core = core;
	mopen_current = f;
	out->code = (candidate ? candidate : oracle_obs_open_module)(f->slot, f->path, f->data);
	if (stored) {
		out->out_written = 1;
		/* The view's head check reads the head before the call. */
		struct obs_module *now = core ? core->first_module : NULL;
		if (core)
			core->first_module = head;
		mopen_view(&out->stored, stored);
		if (core)
			core->first_module = now;
	}
	mopen_current = NULL;
	mopen_core = NULL;

	if (core) {
		out->head_is_out = stored && core->first_module == stored;
		out->head_unchanged = core->first_module == head;
	}
	if (stored) {
		bfree(stored->bin_path);
		bfree(stored->mod_name);
		bfree(stored->data_path);
		bfree(stored);
	}
	free(head);
	free(core);
	free(f);
	return true;
}
