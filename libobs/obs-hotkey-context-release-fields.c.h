#include "libobs/build/libobs.pch.h"

/* Private storage operations for the Rust context hotkey release
 * (rust/obs-hotkey/src/ffi/context_release.rs). Every call but the lock runs
 * under the recursive hotkey lock; the context and pair layouts stay here. */
extern bool obs_hotkey_seam_lock(void);
extern void obs_hotkey_seam_unlock(void);
void obs_hotkey_unregister_one(obs_hotkey_id id);

bool obs_hotkey_context_release_lock(void);
void obs_hotkey_context_release_unlock(void);
void obs_hotkey_context_release_unregister(size_t id);
size_t obs_hotkey_context_release_next_pair_id(void);
obs_hotkey_pair_t *obs_hotkey_context_release_find_pair(size_t id);
size_t obs_hotkey_context_release_pair_member(const obs_hotkey_pair_t *pair, size_t index);
void obs_hotkey_context_release_remove_pair(obs_hotkey_pair_t *pair);
void obs_hotkey_context_release_free_pair(obs_hotkey_pair_t *pair);
size_t obs_hotkey_context_release_hotkey_count(const struct obs_context_data *context);
size_t obs_hotkey_context_release_hotkey_at(const struct obs_context_data *context, size_t index);
void obs_hotkey_context_release_free_hotkeys(struct obs_context_data *context);
size_t obs_hotkey_context_release_pair_count(const struct obs_context_data *context);
size_t obs_hotkey_context_release_pair_at(const struct obs_context_data *context, size_t index);
void obs_hotkey_context_release_free_pairs(struct obs_context_data *context);
void obs_hotkey_context_release_release_data(struct obs_context_data *context);

#undef HASH_FUNCTION
#define HASH_FUNCTION(s, len, hashv) (hashv) = (unsigned int)(*s % UINT_MAX)

bool obs_hotkey_context_release_lock(void)
{
	return obs_hotkey_seam_lock();
}

void obs_hotkey_context_release_unlock(void)
{
	obs_hotkey_seam_unlock();
}

void obs_hotkey_context_release_unregister(size_t id)
{
	obs_hotkey_unregister_one(id);
}

size_t obs_hotkey_context_release_next_pair_id(void)
{
	return obs->hotkeys.next_pair_id;
}

obs_hotkey_pair_t *obs_hotkey_context_release_find_pair(size_t id)
{
	obs_hotkey_pair_t *pair;
	HASH_FIND(hh, obs->hotkeys.hotkey_pairs, &id, sizeof(size_t), pair);
	return pair;
}

size_t obs_hotkey_context_release_pair_member(const obs_hotkey_pair_t *pair, size_t index)
{
	return pair->id[index];
}

void obs_hotkey_context_release_remove_pair(obs_hotkey_pair_t *pair)
{
	HASH_DEL(obs->hotkeys.hotkey_pairs, pair);
}

void obs_hotkey_context_release_free_pair(obs_hotkey_pair_t *pair)
{
	bfree(pair);
}

size_t obs_hotkey_context_release_hotkey_count(const struct obs_context_data *context)
{
	return context->hotkeys.num;
}

size_t obs_hotkey_context_release_hotkey_at(const struct obs_context_data *context, size_t index)
{
	return context->hotkeys.array[index];
}

void obs_hotkey_context_release_free_hotkeys(struct obs_context_data *context)
{
	da_free(context->hotkeys);
}

size_t obs_hotkey_context_release_pair_count(const struct obs_context_data *context)
{
	return context->hotkey_pairs.num;
}

size_t obs_hotkey_context_release_pair_at(const struct obs_context_data *context, size_t index)
{
	return context->hotkey_pairs.array[index];
}

void obs_hotkey_context_release_free_pairs(struct obs_context_data *context)
{
	da_free(context->hotkey_pairs);
}

void obs_hotkey_context_release_release_data(struct obs_context_data *context)
{
	obs_data_release(context->hotkey_data);
}

#undef HASH_FUNCTION
#define HASH_FUNCTION HASH_SFH
