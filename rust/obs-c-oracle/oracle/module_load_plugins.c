/* Original obs_load_plugins() (#5712) and the real-header adapters of
 * obs-module-load-plugins-fields.c.h on one recording fixture. Under cargo
 * test these adapters are the only definitions of their real names, so the
 * Rust shim reaches this fixture.
 *
 * The fixture checks that binary/data/type/ext/hook/callback and a zeroed
 * struct fail_info are forwarded verbatim to obs_module_paths_find, populates
 * fail_info via load_all_callback using real dstr_cat, observes strlist_split
 * (including delimiter, include_empty, and liveness before dstr_free), checks
 * dstr_free on the active fail_info.fail_modules, compares error->count and
 * every entry of error->failed_modules, and verifies info is untouched.
 *
 * Excluded: NULL info or NULL error pointers, outside the original C contract;
 * end-to-end plugin loading stays in unchanged Tier 2 (test_core_module_load).
 * No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define MLP_BIN_MAX 64
#define MLP_DATA_MAX 64
#define MLP_EXT_MAX 16
#define MLP_RAW_MAX 128
#define MLP_TRACE_MAX 512
#define MLP_OUT_MAX 512

struct oracle_mlp_case {
	uint8_t binary_null;
	uint8_t data_null;
	uint8_t raw_present;
	uint8_t pre_failed_nonnull;
	uint8_t runs;
	uint8_t _pad[3];
	int module_type;
	size_t fail_count;
	size_t pre_count;
	char binary[MLP_BIN_MAX];
	char data[MLP_DATA_MAX];
	char ext[MLP_EXT_MAX];
	char raw_modules[MLP_RAW_MAX];
};

typedef void (*mlp_fn)(struct obs_runtime_module_info *info, struct obs_module_failure_info *error);

struct mlp_fixture {
	const struct oracle_mlp_case *c;
	const char *expected_binary;
	const char *expected_data;
	const char *expected_ext;
	struct fail_info *active_failure;
	unsigned free_calls;
	unsigned split_calls;
	char trace[MLP_TRACE_MAX];
	size_t trace_len;
	size_t out_counts[2];
	uint8_t out_null[2];
	char out_items[2][MLP_OUT_MAX];
	size_t out_items_len[2];
	uint8_t info_intact[2];
};

#if defined(_MSC_VER)
static __declspec(thread) struct mlp_fixture *mlp_current;
#else
static _Thread_local struct mlp_fixture *mlp_current;
#endif

static char **mlp_call_strlist_split(const char *str, char split_ch, bool include_empty)
{
	return strlist_split(str, split_ch, include_empty);
}

static void mlp_call_dstr_free(struct dstr *str)
{
	dstr_free(str);
}

static void mlp_event(char value)
{
	struct mlp_fixture *f = mlp_current;
	if (f && f->trace_len + 1 < sizeof(f->trace)) {
		f->trace[f->trace_len++] = value;
		f->trace[f->trace_len] = '\0';
	}
}

static void mlp_out_append(struct mlp_fixture *f, size_t run, const char *bytes, size_t len)
{
	size_t used = f->out_items_len[run];
	size_t avail = MLP_OUT_MAX - used;
	size_t copy = len < avail ? len : avail;
	if (copy) {
		memcpy(f->out_items[run] + used, bytes, copy);
		f->out_items_len[run] = used + copy;
	}
}

const char *oracle_mlp_get_module_extension(void);
const char *oracle_mlp_get_module_extension(void)
{
	mlp_event('E');
	return mlp_current->expected_ext;
}

void oracle_mlp_add_module_extension(struct dstr *bin_path);
void oracle_mlp_add_module_extension(struct dstr *bin_path)
{
	UNUSED_PARAMETER(bin_path);
	mlp_event('H');
}

void oracle_mlp_load_all_callback(void *param, const struct obs_module_info2 *info);
void oracle_mlp_load_all_callback(void *param, const struct obs_module_info2 *info)
{
	struct mlp_fixture *f = mlp_current;
	struct fail_info *failure = param;
	UNUSED_PARAMETER(info);
	mlp_event('C');
	if (!failure || failure != f->active_failure) {
		mlp_event('!');
		return;
	}
	if (f->c->raw_present)
		dstr_cat(&failure->fail_modules, f->c->raw_modules);
	failure->fail_count = f->c->fail_count;
}

static void mlp_paths_find(const char *bin, const char *data, enum obs_runtime_module_type type, const char *ext,
			   obs_module_add_extension_t add_extension, obs_find_module_callback2_t callback, void *param)
{
	struct mlp_fixture *f = mlp_current;
	struct fail_info *failure = param;
	mlp_event('P');
	if (bin != f->expected_binary)
		mlp_event('b');
	if (data != f->expected_data)
		mlp_event('d');
	if ((int)type != f->c->module_type)
		mlp_event('t');
	if (ext != f->expected_ext)
		mlp_event('e');
	if (add_extension != oracle_mlp_add_module_extension)
		mlp_event('h');
	if (callback != oracle_mlp_load_all_callback)
		mlp_event('k');
	if (!failure) {
		mlp_event('n');
		return;
	}
	if (failure->fail_count != 0 || failure->fail_modules.array != NULL || failure->fail_modules.len != 0 ||
	    failure->fail_modules.capacity != 0)
		mlp_event('z');
	f->active_failure = failure;
	struct obs_module_info2 synthetic = {
		.bin_path = bin,
		.data_path = data,
		.name = "synthetic",
		.type = type,
	};
	if (callback)
		callback(param, &synthetic);
}

static char **mlp_strlist_split(const char *str, char split_ch, bool include_empty)
{
	struct mlp_fixture *f = mlp_current;
	mlp_event('S');
	mlp_event(split_ch);
	mlp_event(include_empty ? '1' : '0');
	f->split_calls++;
	if (f->free_calls > 0)
		mlp_event('!');
	if (f->active_failure && str != f->active_failure->fail_modules.array)
		mlp_event('a');
	return mlp_call_strlist_split(str, split_ch, include_empty);
}

static void mlp_dstr_free(struct dstr *str)
{
	struct mlp_fixture *f = mlp_current;
	mlp_event('F');
	f->free_calls++;
	if (!f->active_failure || str != &f->active_failure->fail_modules)
		mlp_event('!');
	if (f->free_calls > 1)
		mlp_event('!');
	mlp_call_dstr_free(str);
	if (str->array != NULL || str->len != 0 || str->capacity != 0)
		mlp_event('r');
}

void oracle_obs_load_plugins(struct obs_runtime_module_info *info, struct obs_module_failure_info *error);

#define get_module_extension oracle_mlp_get_module_extension
#define obs_host_add_module_extension oracle_mlp_add_module_extension
#define load_all_callback oracle_mlp_load_all_callback
#define obs_module_paths_find mlp_paths_find
#define strlist_split mlp_strlist_split
#define dstr_free mlp_dstr_free
#define obs_load_plugins oracle_obs_load_plugins
#include "module-load-plugins.inc"
#undef obs_load_plugins
#include "module-load-plugins-fields.inc"
#undef dstr_free
#undef strlist_split
#undef obs_module_paths_find
#undef load_all_callback
#undef obs_host_add_module_extension
#undef get_module_extension

static bool mlp_valid(const struct oracle_mlp_case *c)
{
	if (!c || c->runs < 1 || c->runs > 2)
		return false;
	if (!memchr(c->binary, '\0', sizeof(c->binary)))
		return false;
	if (!memchr(c->data, '\0', sizeof(c->data)))
		return false;
	if (!memchr(c->ext, '\0', sizeof(c->ext)))
		return false;
	if (!memchr(c->raw_modules, '\0', sizeof(c->raw_modules)))
		return false;
	return true;
}

static void mlp_run(mlp_fn fn, const struct oracle_mlp_case *c, struct mlp_fixture *f)
{
	memset(f, 0, sizeof(*f));
	f->c = c;
	f->expected_binary = c->binary_null ? NULL : c->binary;
	f->expected_data = c->data_null ? NULL : c->data;
	f->expected_ext = c->ext;
	mlp_current = f;

	char sentinel_buf = '\0';
	char *sentinel_ptr = &sentinel_buf;
	for (uint8_t run = 0; run < c->runs; run++) {
		if (run)
			mlp_event('/');
		f->active_failure = NULL;
		f->free_calls = 0;
		f->split_calls = 0;

		struct obs_runtime_module_info info;
		memset(&info, 0, sizeof(info));
		info.path_info.binary = f->expected_binary;
		info.path_info.data = f->expected_data;
		info.type = (enum obs_runtime_module_type)c->module_type;
		info.name = "untouched-name";
		struct obs_runtime_module_info before = info;

		struct obs_module_failure_info error;
		error.count = c->pre_count;
		error.failed_modules = c->pre_failed_nonnull ? &sentinel_ptr : NULL;

		fn(&info, &error);

		f->info_intact[run] = memcmp(&before, &info, sizeof(info)) == 0 ? 1 : 0;
		f->out_counts[run] = error.count;
		f->out_null[run] = error.failed_modules == NULL ? 1 : 0;
		if (error.failed_modules == &sentinel_ptr) {
			mlp_event('?');
		} else if (error.failed_modules != NULL) {
			for (size_t i = 0; error.failed_modules[i] != NULL; i++) {
				const char *item = error.failed_modules[i];
				size_t len = strlen(item);
				mlp_out_append(f, run, item, len);
				char sep = '\x1f';
				mlp_out_append(f, run, &sep, 1);
			}
			bfree(error.failed_modules);
		}
		if (f->free_calls != 1)
			mlp_event('L');
	}
	mlp_current = NULL;
}

static bool mlp_same(const struct mlp_fixture *a, const struct mlp_fixture *b, uint8_t runs)
{
	if (strcmp(a->trace, b->trace) != 0)
		return false;
	for (uint8_t i = 0; i < runs; i++) {
		if (a->out_counts[i] != b->out_counts[i])
			return false;
		if (a->out_null[i] != b->out_null[i])
			return false;
		if (a->info_intact[i] != b->info_intact[i])
			return false;
		if (a->out_items_len[i] != b->out_items_len[i])
			return false;
		if (a->out_items_len[i] && memcmp(a->out_items[i], b->out_items[i], a->out_items_len[i]) != 0)
			return false;
	}
	return true;
}

/* 0: match, 1: differ, 0x100: invalid case, 0x200: OOM. */
unsigned oracle_module_load_plugins_probe(mlp_fn candidate, const struct oracle_mlp_case *c);
unsigned oracle_module_load_plugins_probe(mlp_fn candidate, const struct oracle_mlp_case *c)
{
	if (!mlp_valid(c))
		return 0x100;
	struct mlp_fixture *orig = malloc(sizeof(*orig));
	struct mlp_fixture *cand = malloc(sizeof(*cand));
	if (!orig || !cand) {
		free(orig);
		free(cand);
		return 0x200;
	}
	mlp_run(oracle_obs_load_plugins, c, orig);
	mlp_run(candidate, c, cand);
	unsigned diff = mlp_same(orig, cand, c->runs) ? 0 : 1;
	free(orig);
	free(cand);
	return diff;
}

static void mlp_copy(char *out, size_t size, const char *text)
{
	if (!size)
		return;
	size_t n = strlen(text);
	if (n >= size)
		n = size - 1;
	memcpy(out, text, n);
	out[n] = '\0';
}

bool oracle_module_load_plugins_trace(mlp_fn candidate, const struct oracle_mlp_case *c, char *trace, size_t trace_size,
				      size_t *out_count, uint8_t *out_null, char *items, size_t items_size);
bool oracle_module_load_plugins_trace(mlp_fn candidate, const struct oracle_mlp_case *c, char *trace, size_t trace_size,
				      size_t *out_count, uint8_t *out_null, char *items, size_t items_size)
{
	if (!mlp_valid(c))
		return false;
	struct mlp_fixture *f = malloc(sizeof(*f));
	if (!f)
		return false;
	mlp_run(candidate ? candidate : oracle_obs_load_plugins, c, f);
	mlp_copy(trace, trace_size, f->trace);
	if (out_count)
		*out_count = f->out_counts[0];
	if (out_null)
		*out_null = f->out_null[0];
	if (items && items_size) {
		size_t copy = f->out_items_len[0];
		if (copy >= items_size)
			copy = items_size - 1;
		if (copy)
			memcpy(items, f->out_items[0], copy);
		items[copy] = '\0';
	}
	free(f);
	return true;
}

static void mlp_adapter_check_body(struct fail_info *failure, void *ctx)
{
	bool *ok = ctx;
	struct mlp_fixture *f = mlp_current;
	*ok = *ok && failure != NULL && failure->fail_count == 0 && failure->fail_modules.array == NULL;
	obs_module_load_plugins_find(f->expected_binary, f->expected_data, f->c->module_type,
				     obs_module_load_plugins_extension(), failure);
	*ok = *ok && obs_module_load_plugins_failure_count(failure) == 2;
	const char *raw = obs_module_load_plugins_failure_modules(failure);
	*ok = *ok && raw != NULL && strcmp(raw, "alpha;beta;") == 0;
	char **split = obs_module_load_plugins_split_failed(raw, ';', false);
	*ok = *ok && split != NULL && strcmp(split[0], "alpha") == 0 && strcmp(split[1], "beta") == 0 &&
	      split[2] == NULL;
	bfree(split);
	obs_module_load_plugins_failure_free(failure);
	*ok = *ok && failure->fail_modules.array == NULL;
}

bool oracle_module_load_plugins_adapters(void);
bool oracle_module_load_plugins_adapters(void)
{
	struct oracle_mlp_case c;
	memset(&c, 0, sizeof(c));
	c.raw_present = 1;
	c.runs = 1;
	c.module_type = (int)OBS_MODULE_TYPE_PLUGIN;
	c.fail_count = 2;
	mlp_copy(c.binary, sizeof(c.binary), "/plugins");
	mlp_copy(c.data, sizeof(c.data), "/data/%module%");
	mlp_copy(c.ext, sizeof(c.ext), ".so");
	mlp_copy(c.raw_modules, sizeof(c.raw_modules), "alpha;beta;");

	struct mlp_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		return false;
	f->c = &c;
	f->expected_binary = c.binary;
	f->expected_data = c.data;
	f->expected_ext = c.ext;
	mlp_current = f;

	struct obs_runtime_module_info info = {
		.path_info = {.binary = c.binary, .data = c.data},
		.type = OBS_MODULE_TYPE_PLUGIN,
		.name = "probe",
	};
	struct obs_module_failure_info error = {.failed_modules = NULL, .count = 0};
	bool ok = true;
	ok = ok && obs_module_load_plugins_info_binary(&info) == c.binary;
	ok = ok && obs_module_load_plugins_info_data(&info) == c.data;
	ok = ok && obs_module_load_plugins_info_type(&info) == (int)OBS_MODULE_TYPE_PLUGIN;
	obs_module_load_plugins_set_error_count(&error, 7);
	ok = ok && error.count == 7;
	char *dummy = NULL;
	obs_module_load_plugins_set_error_failed_modules(&error, &dummy);
	ok = ok && error.failed_modules == &dummy;
	obs_module_load_plugins_with_failure(mlp_adapter_check_body, &ok);
	ok = ok && strcmp(f->trace, "EPCS;0F") == 0;

	mlp_current = NULL;
	free(f);
	return ok;
}
