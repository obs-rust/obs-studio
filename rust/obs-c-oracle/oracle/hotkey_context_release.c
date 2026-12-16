/* Tier 3 (#6961): the unchanged pair remover and context hotkey release of
 * libobs/obs-hotkey-context-release.c.h, renamed
 * oracle_obs_hotkey_unregister_pair_call() and
 * oracle_obs_hotkeys_context_release(), against the Rust ports.
 *
 * Both run on the same thread-local stand-in core (`obs`), with real uthash
 * pairs and a real context whose id arrays are bmalloc darrays. The Rust
 * ports reach that world through the production adapter
 * (libobs/obs-hotkey-context-release-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library). The lock,
 * the single-hotkey remover and the hotkey data release are recording
 * stand-ins on both sides. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <assert.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define HCR_TLS __declspec(thread)
#else
#define HCR_TLS _Thread_local
#endif

#define HCR_MAX 8
#define HCR_TRACE_MAX 128

enum hcr_op {
	HCR_LOCK = 1,
	HCR_UNLOCK,
	HCR_UNREGISTER,
	HCR_DATA,
};

struct hcr_pair {
	size_t pair_id;
	size_t id0;
	size_t id1;
};

/* The world as the Rust test passes it. */
struct hcr_script {
	bool present;
	size_t next_pair_id;
	size_t pair_count;
	struct hcr_pair pairs[HCR_MAX];
	size_t hotkey_count;
	size_t hotkeys[HCR_MAX];
	size_t context_pair_count;
	size_t context_pairs[HCR_MAX];
	bool data;
};

/* What the run did and left behind. */
struct hcr_result {
	size_t trace_len;
	size_t trace[HCR_TRACE_MAX];
	/* Pair ids still registered, in insertion order. */
	size_t remaining_len;
	size_t remaining[HCR_MAX];
	size_t hotkey_num;
	bool hotkey_array;
	size_t pair_num;
	bool pair_array;
};

struct hcr_world {
	struct obs_core core;
	struct obs_context_data context;
	struct hcr_result *result;
	bool present;
	bool locked;
	char data_token;
};

static HCR_TLS struct hcr_world *hcr_current;
static HCR_TLS struct obs_core *hcr_obs;

static void hcr_record(size_t value)
{
	struct hcr_result *result = hcr_current->result;
	assert(result->trace_len < HCR_TRACE_MAX);
	result->trace[result->trace_len++] = value;
}

bool hcr_lock(void);
bool hcr_lock(void)
{
	assert(!hcr_current->locked);
	hcr_record(HCR_LOCK);
	hcr_record(hcr_current->present);
	hcr_current->locked = hcr_current->present;
	return hcr_current->present;
}

void hcr_unlock(void);
void hcr_unlock(void)
{
	assert(hcr_current->locked);
	hcr_record(HCR_UNLOCK);
	hcr_current->locked = false;
}

void hcr_unregister(obs_hotkey_id id);
void hcr_unregister(obs_hotkey_id id)
{
	hcr_record(HCR_UNREGISTER);
	hcr_record(id);
	/* The pair being removed is still registered while its halves go. */
	hcr_record(HASH_COUNT(hcr_obs->hotkeys.hotkey_pairs));
}

void hcr_data_release(obs_data_t *data);
void hcr_data_release(obs_data_t *data)
{
	hcr_record(HCR_DATA);
	hcr_record(data == NULL ? 0 : (data == (obs_data_t *)&hcr_current->data_token ? 1 : 2));
}

#define obs hcr_obs
#define obs_hotkey_seam_lock hcr_lock
#define obs_hotkey_seam_unlock hcr_unlock
#define obs_hotkey_unregister_one hcr_unregister
#define obs_data_release hcr_data_release

/* The production adapter the Rust ports call, under its real names. */
#include "libobs/obs-hotkey-context-release-fields.c.h"

/* The original. */
#define obs_hotkey_unregister_pair_call oracle_obs_hotkey_unregister_pair_call
#define obs_hotkeys_context_release oracle_obs_hotkeys_context_release
void oracle_obs_hotkeys_context_release(struct obs_context_data *context);
#include "libobs/obs-hotkey-context-release.c.h"
#undef obs_hotkeys_context_release
#undef obs_hotkey_unregister_pair_call

#undef obs_data_release
#undef obs_hotkey_unregister_one
#undef obs_hotkey_seam_unlock
#undef obs_hotkey_seam_lock
#undef obs

#undef HASH_FUNCTION
#define HASH_FUNCTION(s, len, hashv) (hashv) = (unsigned int)(*s % UINT_MAX)

/* Build the world from `script`; the returned context and the stand-in core
 * stay current on this thread until oracle_hotkey_context_release_end(). */
struct obs_context_data *oracle_hotkey_context_release_begin(const struct hcr_script *script,
							     struct hcr_result *result);
struct obs_context_data *oracle_hotkey_context_release_begin(const struct hcr_script *script,
							     struct hcr_result *result)
{
	assert(!hcr_current);
	assert(script->pair_count <= HCR_MAX);
	assert(script->hotkey_count <= HCR_MAX);
	assert(script->context_pair_count <= HCR_MAX);

	struct hcr_world *world = calloc(1, sizeof(*world));
	if (!world)
		abort();
	memset(result, 0, sizeof(*result));
	world->result = result;
	world->present = script->present;
	hcr_current = world;
	hcr_obs = &world->core;

	world->core.hotkeys.next_pair_id = script->next_pair_id;
	for (size_t i = 0; i < script->pair_count; i++) {
		obs_hotkey_pair_t *found;
		size_t pair_id = script->pairs[i].pair_id;
		HASH_FIND(hh, world->core.hotkeys.hotkey_pairs, &pair_id, sizeof(size_t), found);
		if (found)
			continue;
		obs_hotkey_pair_t *pair = bzalloc(sizeof(*pair));
		pair->pair_id = pair_id;
		pair->id[0] = script->pairs[i].id0;
		pair->id[1] = script->pairs[i].id1;
		HASH_ADD(hh, world->core.hotkeys.hotkey_pairs, pair_id, sizeof(size_t), pair);
	}
	for (size_t i = 0; i < script->hotkey_count; i++)
		da_push_back(world->context.hotkeys, &script->hotkeys[i]);
	for (size_t i = 0; i < script->context_pair_count; i++)
		da_push_back(world->context.hotkey_pairs, &script->context_pairs[i]);
	world->context.hotkey_data = script->data ? (obs_data_t *)&world->data_token : NULL;
	return &world->context;
}

/* Snapshot what is left, then free the world. */
void oracle_hotkey_context_release_end(void);
void oracle_hotkey_context_release_end(void)
{
	struct hcr_world *world = hcr_current;
	struct hcr_result *result = world->result;
	assert(!world->locked);

	obs_hotkey_pair_t *pair, *tmp;
	HASH_ITER (hh, world->core.hotkeys.hotkey_pairs, pair, tmp) {
		assert(result->remaining_len < HCR_MAX);
		result->remaining[result->remaining_len++] = pair->pair_id;
		HASH_DEL(world->core.hotkeys.hotkey_pairs, pair);
		bfree(pair);
	}
	result->hotkey_num = world->context.hotkeys.num;
	result->hotkey_array = world->context.hotkeys.array != NULL;
	result->pair_num = world->context.hotkey_pairs.num;
	result->pair_array = world->context.hotkey_pairs.array != NULL;
	da_free(world->context.hotkeys);
	da_free(world->context.hotkey_pairs);

	free(world);
	hcr_current = NULL;
	hcr_obs = NULL;
}

#undef HASH_FUNCTION
#define HASH_FUNCTION HASH_SFH
