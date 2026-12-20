/* Test-only oracle: the original libobs/obs-hotkey-pair-call.c.h, unmodified,
 * with its wrapper renamed to oracle_* so it can link next to the Rust shim.
 * The function it calls keeps its real name: the pair-hash lookup
 * obs_hotkey_seam_find_pair(). The C wrapper reads struct obs_hotkey_pair
 * directly, so the helpers below allocate and inspect a real pair; the Rust
 * shim takes its snapshot through obs_hotkey_pair_call_fields(), which the
 * test binary defines. Under cargo test the test binary defines the lookup
 * over real or fake pairs. */
#ifndef _WIN32
#define _GNU_SOURCE
#endif
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>

#define obs_hotkey_pair_call_func oracle_obs_hotkey_pair_call_func
#include "obs-hotkey-pair-call.c.h"
#undef obs_hotkey_pair_call_func

/* The layouts the C uses, in the order of
 * rust/obs-c-oracle/src/hotkey_pair_call.rs. */
enum {
	ORACLE_HOTKEY_PAIR_CALL_LAYOUT_COUNT = 8,
};

size_t oracle_hotkey_pair_call_layout(size_t which);

size_t oracle_hotkey_pair_call_layout(size_t which)
{
	const size_t values[ORACLE_HOTKEY_PAIR_CALL_LAYOUT_COUNT] = {
		sizeof(struct obs_hotkey_pair_call_fields),
		_Alignof(struct obs_hotkey_pair_call_fields),
		offsetof(struct obs_hotkey_pair_call_fields, pair_id),
		offsetof(struct obs_hotkey_pair_call_fields, func),
		offsetof(struct obs_hotkey_pair_call_fields, data),
		sizeof(obs_hotkey_active_func),
		_Alignof(obs_hotkey_active_func),
		sizeof(obs_hotkey_pair_id),
	};
	return which < ORACLE_HOTKEY_PAIR_CALL_LAYOUT_COUNT ? values[which] : 0;
}

obs_hotkey_pair_t *oracle_hotkey_pair_call_new(obs_hotkey_pair_id pair_id, obs_hotkey_active_func func0,
					       obs_hotkey_active_func func1, void *data0, void *data1);
void oracle_hotkey_pair_call_free(obs_hotkey_pair_t *pair);
void oracle_hotkey_pair_call_snapshot(const obs_hotkey_pair_t *pair, obs_hotkey_pair_id *pair_id,
				      obs_hotkey_active_func *func0, obs_hotkey_active_func *func1, void **data0,
				      void **data1);
void oracle_hotkey_pair_call_corrupt(obs_hotkey_pair_t *pair, obs_hotkey_pair_id pair_id);

obs_hotkey_pair_t *oracle_hotkey_pair_call_new(obs_hotkey_pair_id pair_id, obs_hotkey_active_func func0,
					       obs_hotkey_active_func func1, void *data0, void *data1)
{
	obs_hotkey_pair_t *pair = calloc(1, sizeof(*pair));
	if (!pair)
		return NULL;
	pair->pair_id = pair_id;
	pair->func[0] = func0;
	pair->func[1] = func1;
	pair->data[0] = data0;
	pair->data[1] = data1;
	return pair;
}

void oracle_hotkey_pair_call_free(obs_hotkey_pair_t *pair)
{
	free(pair);
}

void oracle_hotkey_pair_call_snapshot(const obs_hotkey_pair_t *pair, obs_hotkey_pair_id *pair_id,
				      obs_hotkey_active_func *func0, obs_hotkey_active_func *func1, void **data0,
				      void **data1)
{
	*pair_id = pair->pair_id;
	*func0 = pair->func[0];
	*func1 = pair->func[1];
	*data0 = pair->data[0];
	*data1 = pair->data[1];
}

void oracle_hotkey_pair_call_corrupt(obs_hotkey_pair_t *pair, obs_hotkey_pair_id pair_id)
{
	pair->pair_id = pair_id;
	pair->func[0] = NULL;
	pair->func[1] = NULL;
	pair->data[0] = NULL;
	pair->data[1] = NULL;
}
