/* Original free_module() (#6361) and the real-header adapters of
 * obs-module-free-fields.c.h on one recording fixture. Under cargo test these
 * adapters are the only definitions of their real names, so the Rust shim
 * reaches this fixture.
 *
 * `obs` is the fixture's own zeroed core. Each case builds up to
 * MFREE_MODULES real struct obs_module records with bzalloc, owned paths,
 * registration ids and lists and metadata, links them into the enabled and
 * disabled lists, and frees one (or NULL). bfree, da_free and
 * free_module_metadata record which allocation they release, free_locale and
 * unload record their calls; the trace, both lists afterwards and every
 * allocation the victim still owns are compared. The fixture then releases
 * whatever is left, so even a broken candidate leaks nothing.
 *
 * Excluded: a module whose list holds a freed or cyclic node, outside the
 * original C contract; end-to-end shutdown and failed-load cleanup stay in
 * unchanged Tier 2 (test_core_module_load, test_module_load_steps,
 * test_create_disabled_module). */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define MFREE_THREAD_LOCAL __declspec(thread)
#else
#define MFREE_THREAD_LOCAL _Thread_local
#endif

#define MFREE_MODULES 6
#define MFREE_LISTS 4
#define MFREE_TRACE_MAX 512
#define MFREE_TRACK_MAX 256
#define MFREE_NULL_VICTIM 0xff

/* flags */
#define MFREE_LIBRARY 0x01
#define MFREE_FREE_LOCALE 0x02
#define MFREE_LOADED 0x04
#define MFREE_UNLOAD 0x08
#define MFREE_METADATA 0x10
#define MFREE_NULL_PATHS 0x20

struct mfree_case {
	uint8_t count;
	uint8_t victim;
	uint8_t enabled_len;
	uint8_t disabled_len;
	uint8_t enabled[MFREE_MODULES];
	uint8_t disabled[MFREE_MODULES];
	uint8_t flags[MFREE_MODULES];
	uint8_t state[MFREE_MODULES];
	uint8_t list_len[MFREE_MODULES][MFREE_LISTS];
};

struct mfree_result {
	char trace[MFREE_TRACE_MAX];
	uint8_t enabled_after[MFREE_MODULES + 1];
	uint8_t enabled_after_len;
	uint8_t disabled_after[MFREE_MODULES + 1];
	uint8_t disabled_after_len;
	uint16_t victim_unreleased;
	uint16_t others_released;
};

struct mfree_track {
	void *ptr;
	char kind;
	uint8_t module;
	uint8_t item;
	uint8_t freed;
};

struct mfree_fixture {
	struct mfree_track tracks[MFREE_TRACK_MAX];
	size_t track_count;
	struct mfree_result *out;
	size_t trace_len;
};

static MFREE_THREAD_LOCAL struct mfree_fixture *mfree_current;
static MFREE_THREAD_LOCAL struct obs_core *mfree_core;

static void mfree_real_bfree(void *ptr)
{
	bfree(ptr);
}

static void mfree_real_darray_free(struct darray *da)
{
	darray_free(da);
}

static void mfree_event(char value)
{
	struct mfree_fixture *f = mfree_current;
	if (f && f->out && f->trace_len + 1 < MFREE_TRACE_MAX) {
		f->out->trace[f->trace_len++] = value;
		f->out->trace[f->trace_len] = '\0';
	}
}

static void mfree_track(struct mfree_fixture *f, void *ptr, char kind, size_t module, size_t item)
{
	if (!ptr || f->track_count >= MFREE_TRACK_MAX)
		return;
	struct mfree_track *t = &f->tracks[f->track_count++];
	t->ptr = ptr;
	t->kind = kind;
	t->module = (uint8_t)module;
	t->item = (uint8_t)item;
	t->freed = 0;
}

static struct mfree_track *mfree_find(void *ptr)
{
	struct mfree_fixture *f = mfree_current;
	if (!f || !ptr)
		return NULL;
	for (size_t i = 0; i < f->track_count; i++) {
		if (f->tracks[i].ptr == ptr && !f->tracks[i].freed)
			return &f->tracks[i];
	}
	return NULL;
}

/* Records `op` then the released allocation as kind, module and item, or
 * `0` for NULL and `?` for an allocation the fixture does not own. */
static void mfree_record(char op, void *ptr)
{
	mfree_event(op);
	if (!ptr) {
		mfree_event('0');
		return;
	}
	struct mfree_track *t = mfree_find(ptr);
	if (!t) {
		mfree_event('?');
		return;
	}
	mfree_event(t->kind);
	mfree_event((char)('0' + t->module));
	mfree_event((char)('0' + t->item));
	t->freed = 1;
}

void mfree_bfree(void *ptr);
void mfree_bfree(void *ptr)
{
	struct mfree_track *t = mfree_find(ptr);
	mfree_record('f', ptr);
	if (!ptr || t)
		mfree_real_bfree(ptr);
}

void mfree_da_free(struct darray *da);
void mfree_da_free(struct darray *da)
{
	struct mfree_track *t = mfree_find(da->array);
	mfree_record('a', da->array);
	if (!da->array || t)
		mfree_real_darray_free(da);
}

void mfree_free_module_metadata(struct obs_module_metadata *omi);
void mfree_free_module_metadata(struct obs_module_metadata *omi)
{
	mfree_event('m');
	if (!omi) {
		mfree_event('0');
		return;
	}
	struct mfree_track *t = mfree_find(omi->display_name);
	if (t)
		t->freed = 1;
	free_module_metadata(omi);
}

static void mfree_free_locale(void)
{
	mfree_event('L');
}

static void mfree_unload(void)
{
	mfree_event('U');
}

void oracle_free_module(struct obs_module *mod);

#define obs mfree_core
#define bfree mfree_bfree
#undef da_free
#define da_free(v) mfree_da_free(&(v).da)
#define free_module_metadata mfree_free_module_metadata
#define free_module oracle_free_module
#include "module-free.inc"
#undef free_module
#include "module-free-fields.inc"
#undef free_module_metadata
#undef da_free
#define da_free(v) darray_free(&(v).da)
#undef bfree
#undef obs

typedef void (*mfree_fn)(struct obs_module *mod);

static char *mfree_dup(struct mfree_fixture *f, char kind, size_t module, size_t item)
{
	char text[8] = {kind, (char)('0' + module), (char)('0' + item), '\0'};
	char *dup = bstrdup(text);
	mfree_track(f, dup, kind, module, item);
	return dup;
}

static uint8_t mfree_index(struct obs_module *const *mods, size_t count, const struct obs_module *mod)
{
	for (size_t i = 0; i < count; i++) {
		if (mods[i] == mod)
			return (uint8_t)i;
	}
	return 0xfe;
}

/* Walks a list after the call, stopping at the freed victim (`0xfd`) or an
 * unknown node (`0xfe`) so a broken candidate is never followed into freed
 * memory. */
static uint8_t mfree_walk(struct obs_module *head, struct obs_module *const *mods, size_t count,
			  const struct obs_module *victim, uint8_t *out)
{
	uint8_t len = 0;
	for (struct obs_module *m = head; m && len < MFREE_MODULES + 1;) {
		if (m == victim) {
			out[len++] = 0xfd;
			break;
		}
		uint8_t index = mfree_index(mods, count, m);
		out[len++] = index;
		if (index == 0xfe)
			break;
		m = m->next;
	}
	return len;
}

/* Builds the case's graph on a fresh core, runs `candidate` (the original for
 * NULL) on its victim, and reports the trace, both lists and the victim's
 * unreleased allocations. */
bool oracle_module_free_run(mfree_fn candidate, const struct mfree_case *c, struct mfree_result *out);
bool oracle_module_free_run(mfree_fn candidate, const struct mfree_case *c, struct mfree_result *out)
{
	if (!c || !out || c->count > MFREE_MODULES || c->enabled_len > MFREE_MODULES ||
	    c->disabled_len > MFREE_MODULES || (c->victim != MFREE_NULL_VICTIM && c->victim >= c->count))
		return false;
	for (size_t i = 0; i < c->enabled_len; i++)
		if (c->enabled[i] >= c->count)
			return false;
	for (size_t i = 0; i < c->disabled_len; i++)
		if (c->disabled[i] >= c->count)
			return false;

	struct mfree_fixture *f = calloc(1, sizeof(*f));
	struct obs_core *core = calloc(1, sizeof(*core));
	if (!f || !core) {
		free(f);
		free(core);
		return false;
	}
	memset(out, 0, sizeof(*out));
	f->out = out;

	struct obs_module *mods[MFREE_MODULES] = {0};
	for (size_t i = 0; i < c->count; i++) {
		struct obs_module *mod = bzalloc(sizeof(*mod));
		mfree_track(f, mod, 'M', i, 0);
		uint8_t flags = c->flags[i];
		if (!(flags & MFREE_NULL_PATHS)) {
			mod->mod_name = mfree_dup(f, 'n', i, 0);
			mod->bin_path = mfree_dup(f, 'b', i, 0);
			mod->data_path = mfree_dup(f, 'd', i, 0);
			mod->file = mod->bin_path;
		}
		mod->module = (flags & MFREE_LIBRARY) ? (void *)mod : NULL;
		mod->free_locale = (flags & MFREE_FREE_LOCALE) ? mfree_free_locale : NULL;
		mod->loaded = (flags & MFREE_LOADED) != 0;
		mod->unload = (flags & MFREE_UNLOAD) ? mfree_unload : NULL;
		mod->load_state = (enum obs_module_load_state)c->state[i];
		if (flags & MFREE_METADATA) {
			mod->metadata = bzalloc(sizeof(*mod->metadata));
			mfree_track(f, mod->metadata, 'T', i, 0);
			mod->metadata->display_name = mfree_dup(f, 't', i, 0);
		}
		const char kinds[MFREE_LISTS] = {'s', 'o', 'e', 'v'};
		const char arrays[MFREE_LISTS] = {'S', 'O', 'E', 'V'};
		for (size_t l = 0; l < MFREE_LISTS; l++) {
			struct darray *da = l == 0   ? &mod->sources.da
					    : l == 1 ? &mod->outputs.da
					    : l == 2 ? &mod->encoders.da
						     : &mod->services.da;
			for (size_t k = 0; k < c->list_len[i][l]; k++) {
				char *id = mfree_dup(f, kinds[l], i, k);
				darray_push_back(sizeof(char *), da, &id);
			}
			mfree_track(f, da->array, arrays[l], i, 0);
		}
		mods[i] = mod;
	}
	for (size_t i = 0; i < c->enabled_len; i++)
		mods[c->enabled[i]]->next = i + 1 < c->enabled_len ? mods[c->enabled[i + 1]] : NULL;
	for (size_t i = 0; i < c->disabled_len; i++)
		mods[c->disabled[i]]->next = i + 1 < c->disabled_len ? mods[c->disabled[i + 1]] : NULL;
	core->first_module = c->enabled_len ? mods[c->enabled[0]] : NULL;
	core->first_disabled_module = c->disabled_len ? mods[c->disabled[0]] : NULL;

	struct obs_module *victim = c->victim == MFREE_NULL_VICTIM ? NULL : mods[c->victim];
	mfree_core = core;
	mfree_current = f;
	(candidate ? candidate : oracle_free_module)(victim);
	mfree_current = NULL;
	mfree_core = NULL;

	out->enabled_after_len = mfree_walk(core->first_module, mods, c->count, victim, out->enabled_after);
	out->disabled_after_len =
		mfree_walk(core->first_disabled_module, mods, c->count, victim, out->disabled_after);

	for (size_t i = 0; i < f->track_count; i++) {
		struct mfree_track *t = &f->tracks[i];
		bool victim_owned = c->victim != MFREE_NULL_VICTIM && t->module == c->victim;
		if (victim_owned && !t->freed)
			out->victim_unreleased++;
		if (!victim_owned && t->freed)
			out->others_released++;
	}
	/* Release what is left, list arrays last-but-one and modules last, so
	 * nothing tracked is read after it is freed. */
	for (size_t i = 0; i < f->track_count; i++) {
		struct mfree_track *t = &f->tracks[i];
		if (!t->freed && t->kind != 'M' && t->kind != 'T') {
			mfree_real_bfree(t->ptr);
			t->freed = 1;
		}
	}
	for (size_t i = 0; i < f->track_count; i++) {
		struct mfree_track *t = &f->tracks[i];
		if (!t->freed) {
			mfree_real_bfree(t->ptr);
			t->freed = 1;
		}
	}
	free(core);
	free(f);
	return true;
}
