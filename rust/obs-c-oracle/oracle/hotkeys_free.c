/* Tier 3 (#6973): the unchanged registry teardown of
 * libobs/obs-hotkeys-free.c.h, renamed oracle_obs_hotkeys_free(), against the
 * Rust port.
 *
 * Both run on the same thread-local stand-in core (`obs`) with real uthash
 * hotkeys and pairs, a real bindings darray and real translations. The Rust
 * port reaches that world through the production adapter
 * (libobs/obs-hotkeys-free-fields.c.h, compiled here under its own names,
 * the one definition of each step in the oracle library). The registerer
 * release and every bfree the two files make are recording stand-ins on both
 * sides. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <assert.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define HFR_TLS __declspec(thread)
#else
#define HFR_TLS _Thread_local
#endif

/* Hotkey and pair ids hash as themselves, as in obs-hotkey.c.h. */
#undef HASH_FUNCTION
#define HASH_FUNCTION(s, len, hashv) (hashv) = (unsigned int)(*s % UINT_MAX)

#define HFR_MAX 8
#define HFR_TRACE_MAX 256

enum hfr_op {
	HFR_NAME = 1,
	HFR_DESCRIPTION,
	HFR_REGISTERER,
	HFR_HOTKEY,
	HFR_PAIR,
	HFR_TRANSLATION,
	HFR_OTHER,
};

/* The world as the Rust test passes it. Hotkey and pair ids are unique. */
struct hfr_script {
	size_t hotkey_count;
	size_t hotkeys[HFR_MAX];
	bool names[HFR_MAX];
	bool descriptions[HFR_MAX];
	size_t pair_count;
	size_t pairs[HFR_MAX];
	size_t binding_count;
	size_t translation_count;
	size_t translations[HFR_MAX];
};

/* What the run did and left behind. */
struct hfr_result {
	size_t trace_len;
	size_t trace[HFR_TRACE_MAX];
	bool hotkeys_left;
	bool pairs_left;
	size_t binding_num;
	bool binding_array;
	size_t translations_left;
};

struct hfr_world {
	struct obs_core core;
	struct hfr_result *result;
	size_t hotkey_count;
	obs_hotkey_t *hotkeys[HFR_MAX];
	char *names[HFR_MAX];
	char *descriptions[HFR_MAX];
	size_t pair_count;
	obs_hotkey_pair_t *pairs[HFR_MAX];
};

static HFR_TLS struct hfr_world *hfr_current;
static HFR_TLS struct obs_core *hfr_obs;

static void hfr_record(size_t op, size_t value)
{
	struct hfr_result *result = hfr_current->result;
	assert(result->trace_len + 2 <= HFR_TRACE_MAX);
	result->trace[result->trace_len++] = op;
	result->trace[result->trace_len++] = value;
}

/* Name each pointer the teardown frees by what it was. */
void hfr_bfree(void *ptr);
void hfr_bfree(void *ptr)
{
	struct hfr_world *world = hfr_current;
	size_t op = HFR_OTHER, value = 0;
	for (size_t i = 0; i < world->hotkey_count; i++) {
		if (ptr && ptr == world->names[i]) {
			op = HFR_NAME;
			value = world->hotkeys[i]->id;
			world->names[i] = NULL;
		} else if (ptr && ptr == world->descriptions[i]) {
			op = HFR_DESCRIPTION;
			value = world->hotkeys[i]->id;
			world->descriptions[i] = NULL;
		} else if (ptr && ptr == world->hotkeys[i]) {
			op = HFR_HOTKEY;
			value = world->hotkeys[i]->id;
			world->hotkeys[i] = NULL;
		}
		if (op != HFR_OTHER)
			break;
	}
	for (size_t i = 0; op == HFR_OTHER && ptr && i < world->pair_count; i++) {
		if (ptr == world->pairs[i]) {
			op = HFR_PAIR;
			value = world->pairs[i]->pair_id;
			world->pairs[i] = NULL;
		}
	}
	for (size_t i = 0; op == HFR_OTHER && ptr && i < OBS_KEY_LAST_VALUE; i++) {
		if (ptr == world->core.hotkeys.translations[i]) {
			op = HFR_TRANSLATION;
			value = i;
		}
	}
	hfr_record(op, ptr != NULL ? value : SIZE_MAX);
	bfree(ptr);
}

void hfr_release_registerer(obs_hotkey_t *hotkey);
void hfr_release_registerer(obs_hotkey_t *hotkey)
{
	/* Still out of the hash, name and description already gone. */
	obs_hotkey_t *found;
	HASH_FIND(hh, hfr_obs->hotkeys.hotkeys, &hotkey->id, sizeof(hotkey->id), found);
	assert(!found);
	hfr_record(HFR_REGISTERER, hotkey->id);
}

#define obs hfr_obs
#define bfree hfr_bfree
#define obs_hotkey_unregister_release_registerer hfr_release_registerer

/* The production adapter the Rust port calls, under its real names. */
#include "libobs/obs-hotkeys-free-fields.c.h"

/* The original. */
#define obs_hotkeys_free oracle_obs_hotkeys_free
void oracle_obs_hotkeys_free(void);
#include "libobs/obs-hotkeys-free.c.h"
#undef obs_hotkeys_free

#undef obs_hotkey_unregister_release_registerer
#undef bfree
#undef obs

/* Build the world from `script`; the stand-in core stays current on this
 * thread until oracle_hotkeys_free_end(). */
void oracle_hotkeys_free_begin(const struct hfr_script *script, struct hfr_result *result);
void oracle_hotkeys_free_begin(const struct hfr_script *script, struct hfr_result *result)
{
	assert(!hfr_current);
	assert(script->hotkey_count <= HFR_MAX);
	assert(script->pair_count <= HFR_MAX);
	assert(script->translation_count <= HFR_MAX);

	struct hfr_world *world = calloc(1, sizeof(*world));
	if (!world)
		abort();
	memset(result, 0, sizeof(*result));
	world->result = result;
	hfr_current = world;
	hfr_obs = &world->core;

	for (size_t i = 0; i < script->hotkey_count; i++) {
		obs_hotkey_t *hotkey = bzalloc(sizeof(*hotkey));
		hotkey->id = script->hotkeys[i];
		hotkey->name = script->names[i] ? bstrdup("name") : NULL;
		hotkey->description = script->descriptions[i] ? bstrdup("description") : NULL;
		HASH_ADD(hh, world->core.hotkeys.hotkeys, id, sizeof(obs_hotkey_id), hotkey);
		world->hotkeys[i] = hotkey;
		world->names[i] = hotkey->name;
		world->descriptions[i] = hotkey->description;
	}
	world->hotkey_count = script->hotkey_count;
	for (size_t i = 0; i < script->pair_count; i++) {
		obs_hotkey_pair_t *pair = bzalloc(sizeof(*pair));
		pair->pair_id = script->pairs[i];
		HASH_ADD(hh, world->core.hotkeys.hotkey_pairs, pair_id, sizeof(obs_hotkey_pair_id), pair);
		world->pairs[i] = pair;
	}
	world->pair_count = script->pair_count;
	for (size_t i = 0; i < script->binding_count; i++)
		da_push_back_new(world->core.hotkeys.bindings);
	for (size_t i = 0; i < script->translation_count; i++) {
		size_t key = script->translations[i] % OBS_KEY_LAST_VALUE;
		bfree(world->core.hotkeys.translations[key]);
		world->core.hotkeys.translations[key] = bstrdup("translation");
	}
}

/* Snapshot what is left, then free the world. */
void oracle_hotkeys_free_end(void);
void oracle_hotkeys_free_end(void)
{
	struct hfr_world *world = hfr_current;
	struct hfr_result *result = world->result;

	result->hotkeys_left = world->core.hotkeys.hotkeys != NULL;
	result->pairs_left = world->core.hotkeys.hotkey_pairs != NULL;
	result->binding_num = world->core.hotkeys.bindings.num;
	result->binding_array = world->core.hotkeys.bindings.array != NULL;
	for (size_t i = 0; i < OBS_KEY_LAST_VALUE; i++) {
		if (world->core.hotkeys.translations[i]) {
			result->translations_left++;
			bfree(world->core.hotkeys.translations[i]);
		}
	}
	da_free(world->core.hotkeys.bindings);

	free(world);
	hfr_current = NULL;
	hfr_obs = NULL;
}

#undef HASH_FUNCTION
#define HASH_FUNCTION HASH_SFH
