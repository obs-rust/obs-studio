/* Original obs_load_core_modules() and find_core_module() (#6356), and the
 * real-header adapters of obs-module-load-core-fields.c.h, on one recording
 * fixture. Under cargo test these adapters are the only definitions of their
 * real names, so the Rust shim reaches this fixture.
 *
 * Loading: `obs` is the fixture's own zeroed core; load_core_modules() is a
 * recording platform walk that checks it gets load_all_callback and a zeroed
 * struct fail_info, then calls the callback once, which stores the case's
 * failure count and failed names; dstr_free() is checked to release exactly
 * that accumulator. The trace, each return and the cached flag are compared.
 *
 * Finding: the original calls the original C module-name helpers
 * (oracle/module_names.c, oracle/module_load_rules.c) all the way down, on
 * the real file system; blog() records the formatted warning. The Rust
 * candidate warns through the same recorder (its Calls trait).
 *
 * Excluded: a NULL info, outside the original C contract; end-to-end core
 * module loading stays in unchanged Tier 2 (test_core_module_load). */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define MLCORE_THREAD_LOCAL __declspec(thread)
#else
#define MLCORE_THREAD_LOCAL _Thread_local
#endif

#define MLCORE_TRACE_MAX 64
#define MLCORE_TEXT_MAX 256
#define MLCORE_RUNS 3

struct mlcore_load_result {
	uint8_t ret[MLCORE_RUNS];
	uint8_t loaded_after;
	char trace[MLCORE_TRACE_MAX];
};

struct mlcore_find_result {
	uint8_t ret;
	uint8_t name_null;
	uint8_t paths_intact;
	uint8_t type_intact;
	size_t name_offset;
	unsigned callbacks;
	unsigned logs;
	int log_level;
	int cb_type;
	char cb_bin[MLCORE_TEXT_MAX];
	char cb_data[MLCORE_TEXT_MAX];
	char cb_name[MLCORE_TEXT_MAX];
	char log[MLCORE_TEXT_MAX];
};

struct mlcore_fixture {
	const size_t *fail_counts;
	const char *fail_text;
	struct fail_info *active;
	struct mlcore_load_result *load;
	struct mlcore_find_result *find;
	size_t trace_len;
};

static MLCORE_THREAD_LOCAL struct mlcore_fixture *mlcore_current;
static MLCORE_THREAD_LOCAL struct obs_core *mlcore_core;
static MLCORE_THREAD_LOCAL size_t mlcore_run;

static void mlcore_event(char value)
{
	struct mlcore_fixture *f = mlcore_current;
	if (f && f->load && f->trace_len + 1 < MLCORE_TRACE_MAX) {
		f->load->trace[f->trace_len++] = value;
		f->load->trace[f->trace_len] = '\0';
	}
}

static void mlcore_real_dstr_free(struct dstr *str)
{
	dstr_free(str);
}

static void mlcore_copy(char *out, size_t size, const char *text)
{
	if (!text) {
		out[0] = '\0';
		return;
	}
	size_t n = strlen(text);
	if (n >= size)
		n = size - 1;
	memcpy(out, text, n);
	out[n] = '\0';
}

const char *mlcore_get_module_extension(void);
const char *mlcore_get_module_extension(void)
{
	mlcore_event('E');
	return ".so";
}

void mlcore_load_all_callback(void *param, const struct obs_module_info2 *info);
void mlcore_load_all_callback(void *param, const struct obs_module_info2 *info)
{
	struct mlcore_fixture *f = mlcore_current;
	struct fail_info *failure = param;
	UNUSED_PARAMETER(info);
	mlcore_event('C');
	if (!failure || failure != f->active) {
		mlcore_event('!');
		return;
	}
	failure->fail_count = f->fail_counts[mlcore_run];
	if (f->fail_text && failure->fail_count)
		dstr_cat(&failure->fail_modules, f->fail_text);
}

void mlcore_load_core_modules(obs_find_module_callback2_t callback, void *data);
void mlcore_load_core_modules(obs_find_module_callback2_t callback, void *data)
{
	struct mlcore_fixture *f = mlcore_current;
	struct fail_info *failure = data;
	mlcore_event('L');
	if (callback != mlcore_load_all_callback)
		mlcore_event('k');
	if (!failure) {
		mlcore_event('n');
		return;
	}
	if (failure->fail_count != 0 || failure->fail_modules.array != NULL || failure->fail_modules.len != 0 ||
	    failure->fail_modules.capacity != 0)
		mlcore_event('z');
	f->active = failure;
	struct obs_module_info2 info = {0};
	callback(data, &info);
}

void mlcore_dstr_free(struct dstr *str);
void mlcore_dstr_free(struct dstr *str)
{
	struct mlcore_fixture *f = mlcore_current;
	mlcore_event('F');
	if (!f->active || str != &f->active->fail_modules)
		mlcore_event('!');
	mlcore_real_dstr_free(str);
	f->active = NULL;
}

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
void oracle_module_load_core_blog(int level, const char *format, ...);
#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
void oracle_module_load_core_blog(int level, const char *format, ...)
{
	struct mlcore_fixture *f = mlcore_current;
	if (!f || !f->find)
		return;
	va_list args;
	va_start(args, format);
	vsnprintf(f->find->log, sizeof(f->find->log), format, args);
	va_end(args);
	f->find->log_level = level;
	f->find->logs++;
}

const char *oracle_obs_module_names_file_name(const char *path);
bool oracle_obs_module_names_find_core(const char *binary, const char *name, const char *data,
				       enum obs_runtime_module_type type, const char *ext,
				       obs_find_module_callback2_t callback, void *param);
bool oracle_obs_module_load_rules_is_core(uint32_t type);
bool oracle_obs_module_load_rules_core_loaded(size_t fail_count);

bool oracle_obs_load_core_modules(void);
bool oracle_find_core_module(struct obs_runtime_module_info *info, obs_find_module_callback2_t callback, void *data);

#define obs mlcore_core
#define get_module_extension mlcore_get_module_extension
#define load_all_callback mlcore_load_all_callback
#define load_core_modules mlcore_load_core_modules
#define dstr_free mlcore_dstr_free
#define blog oracle_module_load_core_blog
#define obs_module_names_file_name oracle_obs_module_names_file_name
#define obs_module_names_find_core oracle_obs_module_names_find_core
#define obs_module_load_rules_is_core oracle_obs_module_load_rules_is_core
#define obs_module_load_rules_core_loaded oracle_obs_module_load_rules_core_loaded
#define obs_load_core_modules oracle_obs_load_core_modules
#define find_core_module oracle_find_core_module
#include "module-load-core.inc"
#undef find_core_module
#undef obs_load_core_modules
#undef obs_module_load_rules_core_loaded
#undef obs_module_load_rules_is_core
#undef obs_module_names_find_core
#undef obs_module_names_file_name
#undef blog
#include "module-load-core-fields.inc"
#undef dstr_free
#undef load_core_modules
#undef load_all_callback
#undef get_module_extension
#undef obs

typedef bool (*mlcore_load_fn)(void);
typedef bool (*mlcore_find_fn)(struct obs_runtime_module_info *info, obs_find_module_callback2_t callback, void *data);

/* Calls `candidate` (the original for NULL) `runs` times on a fresh core whose
 * cached flag starts as `loaded_before`; call i fails `fail_counts[i]` core
 * modules. */
bool oracle_module_load_core_load_run(mlcore_load_fn candidate, uint8_t loaded_before, size_t runs,
				      const size_t *fail_counts, const char *fail_text, struct mlcore_load_result *out);
bool oracle_module_load_core_load_run(mlcore_load_fn candidate, uint8_t loaded_before, size_t runs,
				      const size_t *fail_counts, const char *fail_text, struct mlcore_load_result *out)
{
	if (!out || !fail_counts || runs < 1 || runs > MLCORE_RUNS)
		return false;
	struct obs_core *core = calloc(1, sizeof(*core));
	if (!core)
		return false;
	memset(out, 0, sizeof(*out));
	struct mlcore_fixture fixture = {.fail_counts = fail_counts, .fail_text = fail_text, .load = out};
	core->core_modules_loaded = loaded_before != 0;
	mlcore_core = core;
	mlcore_current = &fixture;
	mlcore_load_fn fn = candidate ? candidate : oracle_obs_load_core_modules;
	for (mlcore_run = 0; mlcore_run < runs; mlcore_run++) {
		if (mlcore_run)
			mlcore_event('/');
		out->ret[mlcore_run] = fn() ? 1 : 0;
		if (fixture.active)
			mlcore_event('L'); /* the accumulator was never released */
	}
	out->loaded_after = core->core_modules_loaded ? 1 : 0;
	mlcore_current = NULL;
	mlcore_core = NULL;
	mlcore_run = 0;
	free(core);
	return true;
}

static void mlcore_find_callback(void *param, const struct obs_module_info2 *info)
{
	struct mlcore_find_result *out = param;
	out->callbacks++;
	mlcore_copy(out->cb_bin, sizeof(out->cb_bin), info->bin_path);
	mlcore_copy(out->cb_data, sizeof(out->cb_data), info->data_path);
	mlcore_copy(out->cb_name, sizeof(out->cb_name), info->name);
	out->cb_type = (int)info->type;
}

/* Calls `candidate` (the original for NULL) once on an info built from the
 * arguments, with a recording callback (none for `null_callback`). */
bool oracle_module_load_core_find_run(mlcore_find_fn candidate, const char *binary, const char *data, int type,
				      uint8_t null_callback, struct mlcore_find_result *out);
bool oracle_module_load_core_find_run(mlcore_find_fn candidate, const char *binary, const char *data, int type,
				      uint8_t null_callback, struct mlcore_find_result *out)
{
	if (!out)
		return false;
	memset(out, 0, sizeof(*out));
	struct mlcore_fixture fixture = {.find = out};
	struct obs_runtime_module_info info;
	memset(&info, 0, sizeof(info));
	info.path_info.binary = binary;
	info.path_info.data = data;
	info.type = (enum obs_runtime_module_type)type;
	info.name = "before";
	mlcore_current = &fixture;
	mlcore_find_fn fn = candidate ? candidate : oracle_find_core_module;
	out->ret = fn(&info, null_callback ? NULL : mlcore_find_callback, out) ? 1 : 0;
	mlcore_current = NULL;
	out->paths_intact = info.path_info.binary == binary && info.path_info.data == data;
	out->type_intact = (int)info.type == type;
	out->name_null = info.name == NULL;
	out->name_offset = (info.name && binary) ? (size_t)(info.name - binary) : SIZE_MAX;
	return true;
}

/* sizeof and offsets of struct obs_runtime_module_info, for the Rust mirror. */
size_t oracle_module_load_core_info_layout(size_t index);
size_t oracle_module_load_core_info_layout(size_t index)
{
	const size_t layout[] = {sizeof(struct obs_runtime_module_info),
				 _Alignof(struct obs_runtime_module_info),
				 offsetof(struct obs_runtime_module_info, path_info.binary),
				 offsetof(struct obs_runtime_module_info, path_info.data),
				 offsetof(struct obs_runtime_module_info, type),
				 offsetof(struct obs_runtime_module_info, name),
				 sizeof(enum obs_runtime_module_type)};
	return index < sizeof(layout) / sizeof(layout[0]) ? layout[index] : SIZE_MAX;
}
