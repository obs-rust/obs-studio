/* Original load_all_callback() (#6379) and the real-header adapters of
 * obs-module-load-callback-fields.c.h on one recording fixture. Under cargo
 * test these adapters are the only definitions of their real names, so the
 * Rust shim reaches this fixture.
 *
 * `obs` is the fixture's own zeroed core with the case's safe and disabled
 * module lists. get_plugin_info, obs_in_core_module_list, obs_get_module,
 * obs_create_disabled_module, obs_open_module, obs_init_module, free_module
 * and blog are recording stand-ins that answer what the case says; the loaded,
 * opened and disabled modules are the fixture's own. The trace (every call,
 * whether it got the info's own paths and the fixture's modules, every log
 * line), the fail info's list and count, and the type each module ends with
 * are compared. The original's list-matching and load-rule helpers are the
 * original C (oracle/module_names.c, oracle/module_load_rules.c); the shim's
 * are their Rust ports. dstr_cat is the real one.
 *
 * Excluded: real module discovery, libraries and module records, which stay
 * in unchanged Tier 2 (test_core_module_load, test_module_load_steps and
 * every test that loads a module stub). */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define MLCB_THREAD_LOCAL __declspec(thread)
#else
#define MLCB_THREAD_LOCAL _Thread_local
#endif

#define MLCB_NAME_MAX 16
#define MLCB_STR_MAX 64
#define MLCB_LIST_MAX 3
#define MLCB_DISABLED_MAX 2
#define MLCB_TRACE_MAX 1024
#define MLCB_UNSET 0x77u

struct mlcb_case {
	uint32_t type;
	int32_t code;
	uint8_t plugin;
	uint8_t core_name;
	uint8_t loaded;
	uint8_t init;
	uint8_t has_fail_info;
	uint8_t safe_count;
	uint8_t disabled_count;
	uint8_t _pad;
	char name[MLCB_NAME_MAX];
	char bin_path[MLCB_STR_MAX];
	char data_path[MLCB_STR_MAX];
	char safe[MLCB_LIST_MAX][MLCB_NAME_MAX];
	char disabled[MLCB_LIST_MAX][MLCB_NAME_MAX];
};

struct mlcb_result {
	uint32_t fail_count;
	uint32_t disabled_made;
	uint32_t opened_type;
	uint32_t disabled_type[MLCB_DISABLED_MAX];
	char fail_modules[128];
	char trace[MLCB_TRACE_MAX];
};

struct mlcb_fixture {
	const struct mlcb_case *c;
	struct mlcb_result *out;
	const struct obs_module_info2 *info;
	size_t trace_len;
	struct obs_module loaded;
	struct obs_module opened;
	struct obs_module disabled[MLCB_DISABLED_MAX];
	char loaded_path[MLCB_STR_MAX];
};

static MLCB_THREAD_LOCAL struct mlcb_fixture *mlcb_current;
static MLCB_THREAD_LOCAL struct obs_core *mlcb_core;

static void mlcb_event(char value)
{
	struct mlcb_fixture *f = mlcb_current;
	if (f && f->trace_len + 1 < MLCB_TRACE_MAX) {
		f->out->trace[f->trace_len++] = value;
		f->out->trace[f->trace_len] = '\0';
	}
}

static void mlcb_events(const char *text)
{
	for (; *text; text++)
		mlcb_event(*text);
}

/* Whether a call got the info's own strings. */
static void mlcb_same(const char *got, const char *want)
{
	mlcb_event(got == want ? '=' : '~');
}

static char mlcb_module_id(const obs_module_t *module)
{
	struct mlcb_fixture *f = mlcb_current;
	if (!module)
		return '0';
	if (module == &f->loaded)
		return 'l';
	if (module == &f->opened)
		return 'o';
	for (size_t i = 0; i < MLCB_DISABLED_MAX; i++) {
		if (module == &f->disabled[i])
			return (char)('a' + i);
	}
	return '?';
}

void mlcb_plugin_info(const char *path, bool *is_obs_plugin);
void mlcb_plugin_info(const char *path, bool *is_obs_plugin)
{
	mlcb_event('P');
	mlcb_same(path, mlcb_current->info->bin_path);
	*is_obs_plugin = mlcb_current->c->plugin != 0;
}

bool mlcb_in_core_module_list(const char *name);
bool mlcb_in_core_module_list(const char *name)
{
	mlcb_event('C');
	mlcb_same(name, mlcb_current->info->name);
	return mlcb_current->c->core_name != 0;
}

obs_module_t *mlcb_get_module(const char *name);
obs_module_t *mlcb_get_module(const char *name)
{
	mlcb_event('G');
	mlcb_same(name, mlcb_current->info->name);
	return mlcb_current->c->loaded ? &mlcb_current->loaded : NULL;
}

bool mlcb_create_disabled_module(obs_module_t **module, const char *path, const char *data_path,
				 enum obs_module_load_state state);
bool mlcb_create_disabled_module(obs_module_t **module, const char *path, const char *data_path,
				 enum obs_module_load_state state)
{
	struct mlcb_fixture *f = mlcb_current;
	mlcb_event('D');
	mlcb_event((char)('0' + (int)state));
	mlcb_same(path, f->info->bin_path);
	mlcb_same(data_path, f->info->data_path);
	uint32_t n = f->out->disabled_made;
	if (n < MLCB_DISABLED_MAX) {
		*module = &f->disabled[n];
		f->out->disabled_made++;
	} else {
		mlcb_event('!');
		*module = &f->disabled[MLCB_DISABLED_MAX - 1];
	}
	return true;
}

int mlcb_open_module(obs_module_t **module, const char *path, const char *data_path);
int mlcb_open_module(obs_module_t **module, const char *path, const char *data_path)
{
	struct mlcb_fixture *f = mlcb_current;
	mlcb_event('O');
	mlcb_same(path, f->info->bin_path);
	mlcb_same(data_path, f->info->data_path);
	if (f->c->code == MODULE_SUCCESS)
		*module = &f->opened;
	return f->c->code;
}

bool mlcb_init_module(obs_module_t *module);
bool mlcb_init_module(obs_module_t *module)
{
	mlcb_event('I');
	mlcb_event(mlcb_module_id(module));
	return mlcb_current->c->init != 0;
}

void mlcb_free_module(obs_module_t *module);
void mlcb_free_module(obs_module_t *module)
{
	mlcb_event('F');
	mlcb_event(mlcb_module_id(module));
}

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
void oracle_module_load_callback_blog(int level, const char *format, ...);
#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
void oracle_module_load_callback_blog(int level, const char *format, ...)
{
	char text[256];
	va_list args;
	va_start(args, format);
	vsnprintf(text, sizeof(text), format, args);
	va_end(args);
	mlcb_event('[');
	mlcb_event((char)('0' + level / 100));
	mlcb_events(text);
	mlcb_event(']');
}

enum obs_module_load_rules_list oracle_obs_module_load_rules_safe_list(size_t num);
enum obs_module_load_rules_list oracle_obs_module_load_rules_disabled_list(size_t num);
bool oracle_obs_module_load_rules_is_core(uint32_t type);
uint32_t oracle_obs_module_load_rules_open_route(int code, uint32_t *state);
uint32_t oracle_obs_module_load_rules_init_route(bool ok, uint32_t *state);
bool oracle_obs_module_load_rules_count_failure(bool has_fail_info);
enum obs_module_load_rules_skip oracle_obs_module_load_rules_skip_step(enum obs_module_load_rules_skip step,
								       uint32_t type, bool value);
bool oracle_obs_module_names_listed(char *const *names, size_t num, const char *name);

void oracle_load_all_callback(void *param, const struct obs_module_info2 *info);

#define obs mlcb_core
#define get_plugin_info mlcb_plugin_info
#define obs_in_core_module_list mlcb_in_core_module_list
#define obs_get_module mlcb_get_module
#define obs_create_disabled_module mlcb_create_disabled_module
#define obs_open_module mlcb_open_module
#define obs_init_module mlcb_init_module
#define free_module mlcb_free_module

#define blog oracle_module_load_callback_blog
#define obs_module_load_rules_safe_list oracle_obs_module_load_rules_safe_list
#define obs_module_load_rules_disabled_list oracle_obs_module_load_rules_disabled_list
#define obs_module_load_rules_is_core oracle_obs_module_load_rules_is_core
#define obs_module_load_rules_open_route oracle_obs_module_load_rules_open_route
#define obs_module_load_rules_init_route oracle_obs_module_load_rules_init_route
#define obs_module_load_rules_count_failure oracle_obs_module_load_rules_count_failure
#define obs_module_load_rules_skip_step oracle_obs_module_load_rules_skip_step
#define obs_module_names_listed oracle_obs_module_names_listed
#define load_all_callback oracle_load_all_callback
#include "module-load-callback.inc"
#undef load_all_callback
#undef obs_module_names_listed
#undef obs_module_load_rules_skip_step
#undef obs_module_load_rules_count_failure
#undef obs_module_load_rules_init_route
#undef obs_module_load_rules_open_route
#undef obs_module_load_rules_is_core
#undef obs_module_load_rules_disabled_list
#undef obs_module_load_rules_safe_list
#undef blog

#include "module-load-callback-fields.inc"
#undef free_module
#undef obs_init_module
#undef obs_open_module
#undef obs_create_disabled_module
#undef obs_get_module
#undef obs_in_core_module_list
#undef get_plugin_info
#undef obs

typedef void (*mlcb_fn)(void *param, const struct obs_module_info2 *info);

/* Runs `candidate` (the original for NULL) on the case and reports the trace,
 * the fail info and the module types, then releases the core's lists. */
bool oracle_module_load_callback_run(mlcb_fn candidate, const struct mlcb_case *c, struct mlcb_result *out);
bool oracle_module_load_callback_run(mlcb_fn candidate, const struct mlcb_case *c, struct mlcb_result *out)
{
	if (!c || !out || c->safe_count > MLCB_LIST_MAX || c->disabled_count > MLCB_LIST_MAX ||
	    !memchr(c->name, '\0', MLCB_NAME_MAX) || !memchr(c->bin_path, '\0', MLCB_STR_MAX) ||
	    !memchr(c->data_path, '\0', MLCB_STR_MAX))
		return false;
	for (size_t i = 0; i < MLCB_LIST_MAX; i++) {
		if (!memchr(c->safe[i], '\0', MLCB_NAME_MAX) || !memchr(c->disabled[i], '\0', MLCB_NAME_MAX))
			return false;
	}

	struct mlcb_fixture *f = calloc(1, sizeof(*f));
	struct obs_core *core = calloc(1, sizeof(*core));
	if (!f || !core) {
		free(f);
		free(core);
		return false;
	}
	memset(out, 0, sizeof(*out));

	/* The lists hold pointers into a copy of the case's names. */
	char names[2][MLCB_LIST_MAX][MLCB_NAME_MAX];
	char *safe[MLCB_LIST_MAX];
	char *disabled[MLCB_LIST_MAX];
	memcpy(names[0], c->safe, sizeof(names[0]));
	memcpy(names[1], c->disabled, sizeof(names[1]));
	for (size_t i = 0; i < MLCB_LIST_MAX; i++) {
		safe[i] = names[0][i];
		disabled[i] = names[1][i];
	}
	core->safe_modules.array = safe;
	core->safe_modules.num = c->safe_count;
	core->safe_modules.capacity = MLCB_LIST_MAX;
	core->disabled_modules.array = disabled;
	core->disabled_modules.num = c->disabled_count;
	core->disabled_modules.capacity = MLCB_LIST_MAX;

	snprintf(f->loaded_path, sizeof(f->loaded_path), "loaded/%s.so", c->name);
	f->loaded.bin_path = f->loaded_path;
	f->loaded.module_type = (enum obs_runtime_module_type)MLCB_UNSET;
	f->opened.module_type = (enum obs_runtime_module_type)MLCB_UNSET;
	for (size_t i = 0; i < MLCB_DISABLED_MAX; i++)
		f->disabled[i].module_type = (enum obs_runtime_module_type)MLCB_UNSET;

	struct obs_module_info2 info = {
		.bin_path = c->bin_path,
		.data_path = c->data_path,
		.name = c->name,
		.type = (enum obs_runtime_module_type)c->type,
	};
	struct fail_info fail = {0};
	dstr_copy(&fail.fail_modules, "before;");
	fail.fail_count = 1;

	f->c = c;
	f->out = out;
	f->info = &info;
	mlcb_core = core;
	mlcb_current = f;
	(candidate ? candidate : oracle_load_all_callback)(c->has_fail_info ? &fail : NULL, &info);
	mlcb_current = NULL;
	mlcb_core = NULL;

	out->fail_count = (uint32_t)fail.fail_count;
	if (fail.fail_modules.array)
		snprintf(out->fail_modules, sizeof(out->fail_modules), "%s", fail.fail_modules.array);
	out->opened_type = (uint32_t)f->opened.module_type;
	for (size_t i = 0; i < MLCB_DISABLED_MAX; i++)
		out->disabled_type[i] = (uint32_t)f->disabled[i].module_type;

	dstr_free(&fail.fail_modules);
	free(core);
	free(f);
	return true;
}
