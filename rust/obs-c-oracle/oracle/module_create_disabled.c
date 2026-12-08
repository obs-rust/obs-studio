/* Original obs_create_disabled_module() (#5642) and the real-header adapters
 * of obs-module-create-disabled-fields.c.h on one recording fixture. Under
 * cargo test these adapters are the only definitions of their real names, so
 * the Rust shim reaches this fixture.
 *
 * The fixture records exact call order across bstrdup, obs_module_names_file_name,
 * get_module_extension / obs_module_names_module_name, obs_module_load_metadata,
 * and bmemdup; verifies every populated and zero-initialized field of
 * struct obs_module (including owned pointer identity, file offset inside
 * bin_path, all four zeroed darrays, zeroed callbacks, metadata snapshot,
 * return value, *module output, and obs->first_disabled_module prepend chain);
 * and tracks every fixture allocation so even deliberately broken mutants leave
 * zero leaks.
 *
 * Excluded: NULL output pointer or NULL core, outside the original C contract;
 * end-to-end filesystem manifest loading and obs_shutdown cleanup stay in
 * unchanged Tier 2 (test_create_disabled_module). No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define MCD_MAX_STEPS 4
#define MCD_STR_MAX 64
#define MCD_EXT_MAX 16
#define MCD_TRACE_MAX 512
#define MCD_TRACK_MAX 64

struct oracle_mcd_step {
	uint8_t path_null;
	uint8_t data_null;
	uint8_t has_metadata;
	uint8_t _pad;
	int load_state;
	char path[MCD_STR_MAX];
	char data[MCD_STR_MAX];
	char ext[MCD_EXT_MAX];
	char meta_display[MCD_STR_MAX];
	char meta_id[MCD_STR_MAX];
	char meta_ver[MCD_STR_MAX];
};

struct oracle_mcd_case {
	uint8_t runs;
	uint8_t _pad[3];
	struct oracle_mcd_step steps[MCD_MAX_STEPS];
};

typedef bool (*mcd_fn)(obs_module_t **module, const char *path, const char *data_path,
		       enum obs_module_load_state state);

struct mcd_outcome {
	uint8_t ret;
	uint8_t out_written;
	uint8_t out_is_cloned;
	uint8_t head_matches_out;
	uint8_t next_matches_prev;
	uint8_t bin_distinct;
	uint8_t data_distinct;
	uint8_t file_in_bin;
	uint8_t bin_null;
	uint8_t file_null;
	uint8_t mod_name_null;
	uint8_t data_null;
	uint8_t meta_present;
	uint8_t zero_fields_intact;
	size_t file_offset;
	int load_state;
	char bin_path[MCD_STR_MAX];
	char file[MCD_STR_MAX];
	char mod_name[MCD_STR_MAX];
	char data_path[MCD_STR_MAX];
	char meta_display[MCD_STR_MAX];
	char meta_id[MCD_STR_MAX];
	char meta_ver[MCD_STR_MAX];
};

struct mcd_fixture {
	struct obs_core core;
	const struct oracle_mcd_step *cur_step;
	obs_module_t *prev_head;
	unsigned step_dup_count;
	char *last_bin_dup;
	char *last_data_dup;
	const char *last_file;
	char *last_mod_name;
	void *last_cloned;
	void *tracked_bfree[MCD_TRACK_MAX];
	size_t tracked_count;
	char trace[MCD_TRACE_MAX];
	size_t trace_len;
	struct mcd_outcome outcomes[MCD_MAX_STEPS];
};

#if defined(_MSC_VER)
static __declspec(thread) struct mcd_fixture *mcd_current;
#else
static _Thread_local struct mcd_fixture *mcd_current;
#endif

static void mcd_copy(char *out, size_t size, const char *text)
{
	if (!size)
		return;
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

static void mcd_track(struct mcd_fixture *f, void *ptr)
{
	if (!f || !ptr)
		return;
	if (f->tracked_count < MCD_TRACK_MAX)
		f->tracked_bfree[f->tracked_count++] = ptr;
}

static void mcd_event(char value)
{
	struct mcd_fixture *f = mcd_current;
	if (f && f->trace_len + 1 < sizeof(f->trace)) {
		f->trace[f->trace_len++] = value;
		f->trace[f->trace_len] = '\0';
	}
}

static char *mcd_call_bstrdup(const char *str)
{
	return bstrdup(str);
}

static char *mcd_call_bstrdup_n(const char *str, size_t n)
{
	return bstrdup_n(str, n);
}

static void *mcd_call_bmemdup(const void *ptr, size_t size)
{
	return bmemdup(ptr, size);
}

static char *mcd_bstrdup(const char *str)
{
	struct mcd_fixture *f = mcd_current;
	mcd_event('D');
	mcd_event(str ? '1' : '0');
	char *dup = mcd_call_bstrdup(str);
	mcd_track(f, dup);
	if (f) {
		if (f->step_dup_count == 0)
			f->last_bin_dup = dup;
		else if (f->step_dup_count == 1)
			f->last_data_dup = dup;
		f->step_dup_count++;
	}
	return dup;
}

static const char *mcd_file_name(const char *bin_path)
{
	struct mcd_fixture *f = mcd_current;
	mcd_event('N');
	if (f && bin_path != f->last_bin_dup)
		mcd_event('!');
	const char *res = NULL;
	if (bin_path) {
		const char *slash = strrchr(bin_path, '/');
		res = slash ? slash + 1 : bin_path;
	}
	if (f)
		f->last_file = res;
	return res;
}

static const char *mcd_get_module_extension(void)
{
	struct mcd_fixture *f = mcd_current;
	mcd_event('E');
	return (f && f->cur_step) ? f->cur_step->ext : "";
}

static char *mcd_module_name(const char *file, const char *ext)
{
	struct mcd_fixture *f = mcd_current;
	mcd_event('M');
	if (f && file != f->last_file)
		mcd_event('f');
	if (f && f->cur_step && ext != f->cur_step->ext)
		mcd_event('e');
	char *res = NULL;
	if (file) {
		size_t len = strlen(file);
		size_t ext_len = ext ? strlen(ext) : 0;
		if (len > ext_len) {
			res = mcd_call_bstrdup_n(file, len - ext_len);
			mcd_track(f, res);
		}
	}
	if (f)
		f->last_mod_name = res;
	return res;
}

static inline char *mcd_get_module_name(const char *file)
{
	return mcd_module_name(file, mcd_get_module_extension());
}

static bool mcd_zero_fields_ok(const struct obs_module *m)
{
	return m->module == NULL && !m->loaded && m->module_type == OBS_MODULE_TYPE_UNDEFINED && m->load == NULL &&
	       m->unload == NULL && m->post_load == NULL && m->set_locale == NULL && m->get_string == NULL &&
	       m->free_locale == NULL && m->ver == NULL && m->set_pointer == NULL && m->name == NULL &&
	       m->description == NULL && m->author == NULL && m->sources.array == NULL && m->sources.num == 0 &&
	       m->sources.capacity == 0 && m->outputs.array == NULL && m->outputs.num == 0 &&
	       m->outputs.capacity == 0 && m->encoders.array == NULL && m->encoders.num == 0 &&
	       m->encoders.capacity == 0 && m->services.array == NULL && m->services.num == 0 &&
	       m->services.capacity == 0;
}

static int mcd_load_metadata(struct obs_module *mod)
{
	struct mcd_fixture *f = mcd_current;
	mcd_event('L');
	if (!f || !mod || !f->cur_step) {
		mcd_event('!');
		return -1;
	}
	if (mod->bin_path != f->last_bin_dup || mod->file != f->last_file || mod->mod_name != f->last_mod_name ||
	    mod->data_path != f->last_data_dup || mod->next != f->prev_head ||
	    (int)mod->load_state != f->cur_step->load_state || mod->metadata != NULL || !mcd_zero_fields_ok(mod)) {
		mcd_event('!');
	}
	if (!f->cur_step->has_metadata)
		return -1;
	struct obs_module_metadata *meta = bzalloc(sizeof(*meta));
	mcd_track(f, meta);
	meta->display_name = mcd_call_bstrdup(f->cur_step->meta_display);
	mcd_track(f, meta->display_name);
	meta->id = mcd_call_bstrdup(f->cur_step->meta_id);
	mcd_track(f, meta->id);
	meta->version = mcd_call_bstrdup(f->cur_step->meta_ver);
	mcd_track(f, meta->version);
	mod->metadata = meta;
	return 0;
}

static void *mcd_bmemdup(const void *ptr, size_t size)
{
	struct mcd_fixture *f = mcd_current;
	mcd_event('B');
	if (size != sizeof(struct obs_module))
		mcd_event('s');
	void *res = mcd_call_bmemdup(ptr, size);
	mcd_track(f, res);
	if (f)
		f->last_cloned = res;
	return res;
}

bool oracle_obs_create_disabled_module(obs_module_t **module, const char *path, const char *data_path,
				       enum obs_module_load_state state);

#define obs (&mcd_current->core)
#define bstrdup mcd_bstrdup
#define bmemdup mcd_bmemdup
#define obs_module_names_file_name mcd_file_name
#define obs_module_names_module_name mcd_module_name
#define get_module_extension mcd_get_module_extension
#define get_module_name mcd_get_module_name
#define obs_module_load_metadata mcd_load_metadata
#define obs_create_disabled_module oracle_obs_create_disabled_module
#include "module-create-disabled.inc"
#undef obs_create_disabled_module
#include "module-create-disabled-fields.inc"
#undef obs_module_load_metadata
#undef get_module_name
#undef get_module_extension
#undef obs_module_names_module_name
#undef obs_module_names_file_name
#undef bmemdup
#undef bstrdup
#undef obs

static bool mcd_step_valid(const struct oracle_mcd_step *s)
{
	return memchr(s->path, '\0', sizeof(s->path)) != NULL && memchr(s->data, '\0', sizeof(s->data)) != NULL &&
	       memchr(s->ext, '\0', sizeof(s->ext)) != NULL &&
	       memchr(s->meta_display, '\0', sizeof(s->meta_display)) != NULL &&
	       memchr(s->meta_id, '\0', sizeof(s->meta_id)) != NULL &&
	       memchr(s->meta_ver, '\0', sizeof(s->meta_ver)) != NULL;
}

static bool mcd_valid(const struct oracle_mcd_case *c)
{
	if (!c || c->runs < 1 || c->runs > MCD_MAX_STEPS)
		return false;
	for (uint8_t i = 0; i < c->runs; i++) {
		if (!mcd_step_valid(&c->steps[i]))
			return false;
	}
	return true;
}

static void mcd_run(mcd_fn fn, const struct oracle_mcd_case *c, struct mcd_fixture *f)
{
	memset(f, 0, sizeof(*f));
	mcd_current = f;

	struct obs_module sentinel;
	memset(&sentinel, 0, sizeof(sentinel));

	for (uint8_t r = 0; r < c->runs; r++) {
		if (r)
			mcd_event('/');
		const struct oracle_mcd_step *step = &c->steps[r];
		f->cur_step = step;
		f->prev_head = f->core.first_disabled_module;
		f->step_dup_count = 0;
		f->last_bin_dup = NULL;
		f->last_data_dup = NULL;
		f->last_file = NULL;
		f->last_mod_name = NULL;
		f->last_cloned = NULL;

		char path_buf[MCD_STR_MAX];
		char data_buf[MCD_STR_MAX];
		mcd_copy(path_buf, sizeof(path_buf), step->path);
		mcd_copy(data_buf, sizeof(data_buf), step->data);
		const char *path_arg = step->path_null ? NULL : path_buf;
		const char *data_arg = step->data_null ? NULL : data_buf;

		obs_module_t *out = &sentinel;
		bool ret = fn(&out, path_arg, data_arg, (enum obs_module_load_state)step->load_state);

		/* Mutate caller buffers immediately (mirrors test_create_disabled_module.c). */
		memset(path_buf, 'x', sizeof(path_buf) - 1);
		memset(data_buf, 'y', sizeof(data_buf) - 1);

		struct mcd_outcome *o = &f->outcomes[r];
		o->ret = ret ? 1 : 0;
		o->out_written = (out != &sentinel && out != NULL) ? 1 : 0;
		o->out_is_cloned = (out != NULL && out == f->last_cloned) ? 1 : 0;
		o->head_matches_out = (out != &sentinel && f->core.first_disabled_module == out) ? 1 : 0;
		if (o->out_written) {
			o->next_matches_prev = (out->next == f->prev_head) ? 1 : 0;
			o->bin_null = (out->bin_path == NULL) ? 1 : 0;
			o->file_null = (out->file == NULL) ? 1 : 0;
			o->mod_name_null = (out->mod_name == NULL) ? 1 : 0;
			o->data_null = (out->data_path == NULL) ? 1 : 0;
			o->bin_distinct = (path_arg == NULL || out->bin_path != path_arg) ? 1 : 0;
			o->data_distinct = (data_arg == NULL || out->data_path != data_arg) ? 1 : 0;
			if (out->bin_path && out->file) {
				size_t blen = strlen(out->bin_path);
				if (out->file >= out->bin_path && out->file <= out->bin_path + blen) {
					o->file_in_bin = 1;
					o->file_offset = (size_t)(out->file - out->bin_path);
				}
			} else if (!out->bin_path && !out->file) {
				o->file_in_bin = 1;
				o->file_offset = 0;
			}
			o->load_state = (int)out->load_state;
			o->zero_fields_intact = mcd_zero_fields_ok(out) ? 1 : 0;
			mcd_copy(o->bin_path, sizeof(o->bin_path), out->bin_path);
			mcd_copy(o->file, sizeof(o->file), out->file);
			mcd_copy(o->mod_name, sizeof(o->mod_name), out->mod_name);
			mcd_copy(o->data_path, sizeof(o->data_path), out->data_path);
			o->meta_present = (out->metadata != NULL) ? 1 : 0;
			if (out->metadata) {
				mcd_copy(o->meta_display, sizeof(o->meta_display), out->metadata->display_name);
				mcd_copy(o->meta_id, sizeof(o->meta_id), out->metadata->id);
				mcd_copy(o->meta_ver, sizeof(o->meta_ver), out->metadata->version);
			}
		}
	}

	for (size_t i = 0; i < f->tracked_count; i++)
		bfree(f->tracked_bfree[i]);
	f->tracked_count = 0;
	mcd_current = NULL;
}

static bool mcd_outcome_same(const struct mcd_outcome *a, const struct mcd_outcome *b)
{
	return a->ret == b->ret && a->out_written == b->out_written && a->out_is_cloned == b->out_is_cloned &&
	       a->head_matches_out == b->head_matches_out && a->next_matches_prev == b->next_matches_prev &&
	       a->bin_distinct == b->bin_distinct && a->data_distinct == b->data_distinct &&
	       a->file_in_bin == b->file_in_bin && a->bin_null == b->bin_null && a->file_null == b->file_null &&
	       a->mod_name_null == b->mod_name_null && a->data_null == b->data_null &&
	       a->meta_present == b->meta_present && a->zero_fields_intact == b->zero_fields_intact &&
	       a->file_offset == b->file_offset && a->load_state == b->load_state &&
	       strcmp(a->bin_path, b->bin_path) == 0 && strcmp(a->file, b->file) == 0 &&
	       strcmp(a->mod_name, b->mod_name) == 0 && strcmp(a->data_path, b->data_path) == 0 &&
	       strcmp(a->meta_display, b->meta_display) == 0 && strcmp(a->meta_id, b->meta_id) == 0 &&
	       strcmp(a->meta_ver, b->meta_ver) == 0;
}

static bool mcd_same(const struct mcd_fixture *a, const struct mcd_fixture *b, uint8_t runs)
{
	if (strcmp(a->trace, b->trace) != 0)
		return false;
	for (uint8_t i = 0; i < runs; i++) {
		if (!mcd_outcome_same(&a->outcomes[i], &b->outcomes[i]))
			return false;
	}
	return true;
}

/* 0: match, 1: differ, 0x100: invalid case, 0x200: OOM. */
unsigned oracle_module_create_disabled_probe(mcd_fn candidate, const struct oracle_mcd_case *c);
unsigned oracle_module_create_disabled_probe(mcd_fn candidate, const struct oracle_mcd_case *c)
{
	if (!mcd_valid(c))
		return 0x100;
	struct mcd_fixture *orig = malloc(sizeof(*orig));
	struct mcd_fixture *cand = malloc(sizeof(*cand));
	if (!orig || !cand) {
		free(orig);
		free(cand);
		return 0x200;
	}
	mcd_run(oracle_obs_create_disabled_module, c, orig);
	mcd_run(candidate, c, cand);
	unsigned diff = mcd_same(orig, cand, c->runs) ? 0 : 1;
	free(orig);
	free(cand);
	return diff;
}

bool oracle_module_create_disabled_trace(mcd_fn candidate, const struct oracle_mcd_case *c, char *trace,
					 size_t trace_size);
bool oracle_module_create_disabled_trace(mcd_fn candidate, const struct oracle_mcd_case *c, char *trace,
					 size_t trace_size)
{
	if (!mcd_valid(c))
		return false;
	struct mcd_fixture *f = malloc(sizeof(*f));
	if (!f)
		return false;
	mcd_run(candidate ? candidate : oracle_obs_create_disabled_module, c, f);
	mcd_copy(trace, trace_size, f->trace);
	free(f);
	return true;
}

static void mcd_adapter_body(struct obs_module *draft, void *ctx)
{
	bool *ok = ctx;
	struct mcd_fixture *f = mcd_current;
	*ok = *ok && draft != NULL && mcd_zero_fields_ok(draft) && draft->bin_path == NULL && draft->file == NULL &&
	      draft->mod_name == NULL && draft->data_path == NULL && draft->next == NULL && draft->metadata == NULL;
	char *bin = obs_module_create_disabled_strdup(f->cur_step->path);
	obs_module_create_disabled_set_bin_path(draft, bin);
	const char *file = obs_module_create_disabled_file_name(bin);
	obs_module_create_disabled_set_file(draft, file);
	char *mod_name = obs_module_create_disabled_module_name(file);
	obs_module_create_disabled_set_mod_name(draft, mod_name);
	char *data = obs_module_create_disabled_strdup(f->cur_step->data);
	obs_module_create_disabled_set_data_path(draft, data);
	obs_module_t *prev = obs_module_create_disabled_first();
	obs_module_create_disabled_set_next(draft, prev);
	obs_module_create_disabled_set_load_state(draft, f->cur_step->load_state);
	obs_module_create_disabled_init_sources(draft);
	obs_module_create_disabled_init_outputs(draft);
	obs_module_create_disabled_init_encoders(draft);
	obs_module_create_disabled_init_services(draft);
	obs_module_create_disabled_load_metadata(draft);
	obs_module_t *cloned = obs_module_create_disabled_clone(draft);
	obs_module_create_disabled_set_first(cloned);
	*ok = *ok && cloned != NULL && f->core.first_disabled_module == cloned && cloned->bin_path == bin &&
	      cloned->file == file && cloned->mod_name == mod_name && cloned->data_path == data &&
	      cloned->next == prev && (int)cloned->load_state == f->cur_step->load_state && cloned->metadata != NULL &&
	      strcmp(cloned->mod_name, "owned") == 0 && strcmp(cloned->metadata->id, "disabled.id") == 0;
}

bool oracle_module_create_disabled_adapters(void);
bool oracle_module_create_disabled_adapters(void)
{
	struct oracle_mcd_step step;
	memset(&step, 0, sizeof(step));
	step.has_metadata = 1;
	step.load_state = (int)OBS_MODULE_DISABLED_SAFE;
	mcd_copy(step.path, sizeof(step.path), "absent/owned.so");
	mcd_copy(step.data, sizeof(step.data), "/data/owned");
	mcd_copy(step.ext, sizeof(step.ext), ".so");
	mcd_copy(step.meta_display, sizeof(step.meta_display), "Shown");
	mcd_copy(step.meta_id, sizeof(step.meta_id), "disabled.id");
	mcd_copy(step.meta_ver, sizeof(step.meta_ver), "1.2");

	struct mcd_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		return false;
	f->cur_step = &step;
	mcd_current = f;

	bool ok = true;
	obs_module_create_disabled_with_draft(mcd_adapter_body, &ok);
	ok = ok && strcmp(f->trace, "D1NEMD1LB") == 0;

	for (size_t i = 0; i < f->tracked_count; i++)
		bfree(f->tracked_bfree[i]);
	mcd_current = NULL;
	free(f);
	return ok;
}
