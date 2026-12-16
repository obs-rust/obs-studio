/* Tier 3 (#6991): the unchanged binding removal of
 * libobs/obs-hotkey-remove-bindings.c.h, renamed
 * oracle_obs_hotkey_seam_remove_bindings(), against the Rust port.
 *
 * Both run on the same thread-local stand-in core (`obs`) with a real
 * bindings darray. The Rust port reaches it through the production adapter
 * (libobs/obs-hotkey-remove-bindings-fields.c.h, compiled here as
 * oracle_rbd_*, which the test's real-named entries forward to). The binding
 * release is a recording stand-in on both sides; its first call can insert
 * bindings at the front, as a callback that loads bindings would, so the
 * array moves and every index shifts. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <assert.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define RBD_TLS __declspec(thread)
#else
#define RBD_TLS _Thread_local
#endif

#define RBD_MAX 16
#define RBD_LOAD_MAX 4

/* The world as the Rust test passes it. A binding's tag (its key's modifiers)
 * tells it apart. */
struct rbd_script {
	size_t count;
	size_t ids[RBD_MAX];
	bool pressed[RBD_MAX];
	size_t load_count;
	size_t load_ids[RBD_LOAD_MAX];
	bool load_pressed[RBD_LOAD_MAX];
};

/* What the run did and left behind. */
struct rbd_result {
	size_t released_len;
	size_t released[RBD_MAX + RBD_LOAD_MAX];
	size_t count;
	size_t ids[RBD_MAX + RBD_LOAD_MAX];
	size_t tags[RBD_MAX + RBD_LOAD_MAX];
	bool pressed[RBD_MAX + RBD_LOAD_MAX];
};

struct rbd_world {
	struct obs_core core;
	struct rbd_result *result;
	const struct rbd_script *script;
	bool loaded;
};

static RBD_TLS struct rbd_world *rbd_current;
static RBD_TLS struct obs_core *rbd_obs;

void rbd_release(obs_hotkey_binding_t *binding);
void rbd_release(obs_hotkey_binding_t *binding)
{
	struct rbd_world *world = rbd_current;
	struct rbd_result *result = world->result;

	/* The binding is in the array and pressed. */
	assert(binding >= world->core.hotkeys.bindings.array &&
	       binding < world->core.hotkeys.bindings.array + world->core.hotkeys.bindings.num);
	assert(binding->pressed);
	assert(result->released_len < RBD_MAX + RBD_LOAD_MAX);
	binding->pressed = false;
	result->released[result->released_len++] = (size_t)binding->key.modifiers;

	if (world->loaded)
		return;
	world->loaded = true;
	for (size_t i = 0; i < world->script->load_count; i++) {
		obs_hotkey_binding_t *added = da_insert_new(world->core.hotkeys.bindings, i);
		added->hotkey_id = world->script->load_ids[i];
		added->pressed = world->script->load_pressed[i];
		added->key.modifiers = (uint32_t)(RBD_MAX + i);
	}
}

#define obs rbd_obs
#define obs_hotkey_binding_release rbd_release

/* The production adapter the Rust port calls, renamed: the cargo tests define
 * the real names and send them here while a world is current, and to the
 * save/load parity registry otherwise (save_load_parity.rs). */
#define obs_hotkey_remove_bindings_count oracle_rbd_count
#define obs_hotkey_remove_bindings_id oracle_rbd_id
#define obs_hotkey_remove_bindings_pressed oracle_rbd_pressed
#define obs_hotkey_remove_bindings_release oracle_rbd_release
#define obs_hotkey_remove_bindings_move oracle_rbd_move
#define obs_hotkey_remove_bindings_truncate oracle_rbd_truncate
#include "libobs/obs-hotkey-remove-bindings-fields.c.h"
#undef obs_hotkey_remove_bindings_count
#undef obs_hotkey_remove_bindings_id
#undef obs_hotkey_remove_bindings_pressed
#undef obs_hotkey_remove_bindings_release
#undef obs_hotkey_remove_bindings_move
#undef obs_hotkey_remove_bindings_truncate

/* The original. */
#define obs_hotkey_seam_remove_bindings oracle_obs_hotkey_seam_remove_bindings
bool oracle_obs_hotkey_seam_remove_bindings(obs_hotkey_id id);
#include "libobs/obs-hotkey-remove-bindings.c.h"
#undef obs_hotkey_seam_remove_bindings

#undef obs_hotkey_binding_release
#undef obs

/* Build the world from `script`; the stand-in core stays current on this
 * thread until oracle_hotkey_remove_bindings_end(). */
void oracle_hotkey_remove_bindings_begin(const struct rbd_script *script, struct rbd_result *result);
void oracle_hotkey_remove_bindings_begin(const struct rbd_script *script, struct rbd_result *result)
{
	assert(!rbd_current);
	assert(script->count <= RBD_MAX);
	assert(script->load_count <= RBD_LOAD_MAX);

	struct rbd_world *world = calloc(1, sizeof(*world));
	if (!world)
		abort();
	memset(result, 0, sizeof(*result));
	world->result = result;
	world->script = script;
	rbd_current = world;
	rbd_obs = &world->core;

	for (size_t i = 0; i < script->count; i++) {
		obs_hotkey_binding_t *binding = da_push_back_new(world->core.hotkeys.bindings);
		binding->hotkey_id = script->ids[i];
		binding->pressed = script->pressed[i];
		binding->key.modifiers = (uint32_t)i;
	}
}

/* Snapshot what is left, then free the world. */
void oracle_hotkey_remove_bindings_end(void);
void oracle_hotkey_remove_bindings_end(void)
{
	struct rbd_world *world = rbd_current;
	struct rbd_result *result = world->result;

	assert(world->core.hotkeys.bindings.num <= RBD_MAX + RBD_LOAD_MAX);
	result->count = world->core.hotkeys.bindings.num;
	for (size_t i = 0; i < result->count; i++) {
		obs_hotkey_binding_t *binding = &world->core.hotkeys.bindings.array[i];
		result->ids[i] = binding->hotkey_id;
		result->tags[i] = (size_t)binding->key.modifiers;
		result->pressed[i] = binding->pressed;
	}
	da_free(world->core.hotkeys.bindings);

	free(world);
	rbd_current = NULL;
	rbd_obs = NULL;
}

/* Whether a world is current on this thread. */
bool oracle_hotkey_remove_bindings_active(void);
bool oracle_hotkey_remove_bindings_active(void)
{
	return rbd_current != NULL;
}
