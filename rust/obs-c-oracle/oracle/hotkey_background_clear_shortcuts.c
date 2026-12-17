/* Tier 3 (#7011): the unchanged shortcut clearing of
 * libobs/obs-hotkey-background-clear-shortcuts.c.h, renamed
 * oracle_obs_hotkeys_background_clear_shortcuts(), against the Rust port.
 *
 * Both run on a real struct obs_hotkeys_background with a real shortcuts
 * darray and bstrdup'd triggers. The Rust port reaches it through the
 * production adapter (libobs/obs-hotkey-background-clear-shortcuts-fields.c.h,
 * compiled here under its real names). No intentional differences. */
#include "libobs/build/libobs.pch.h"
#include <assert.h>
#include <stdlib.h>
#include <string.h>

#define BCS_MAX 16

/* The background as the Rust test passes it: one trigger per entry, NULL
 * for an entry without one. */
struct bcs_script {
	size_t count;
	const char *triggers[BCS_MAX];
	size_t reserve;
};

/* What a clear left behind, the storage it kept included. */
struct bcs_result {
	size_t num;
	size_t capacity;
	bool same_array;
	uint32_t state;
	uint32_t flags;
	bool app_id_kept;
	bool probe;
	bool retry;
	bool configure;
};

#include "libobs/obs-hotkey-background-clear-shortcuts-fields.c.h"

#define obs_hotkeys_background_clear_shortcuts oracle_obs_hotkeys_background_clear_shortcuts
void oracle_obs_hotkeys_background_clear_shortcuts(struct obs_hotkeys_background *background);
#include "libobs/obs-hotkey-background-clear-shortcuts.c.h"
#undef obs_hotkeys_background_clear_shortcuts

static const char bcs_app_id[] = "com.obsproject.Studio";

struct bcs_world {
	struct obs_hotkeys_background background;
	struct obs_hotkey_background_shortcut *array;
};

/* A background with the script's shortcuts; freed by
 * oracle_hotkey_background_clear_shortcuts_end(). */
struct bcs_world *oracle_hotkey_background_clear_shortcuts_begin(const struct bcs_script *script);
struct bcs_world *oracle_hotkey_background_clear_shortcuts_begin(const struct bcs_script *script)
{
	assert(script->count <= BCS_MAX);
	struct bcs_world *world = calloc(1, sizeof(*world));
	if (!world)
		abort();
	struct obs_hotkeys_background *background = &world->background;
	background->state = OBS_HOTKEYS_BACKGROUND_ACTIVE;
	background->flags = 0xa5a5u;
	background->app_id = bcs_app_id;
	background->probe = true;
	background->configure = true;
	if (script->reserve)
		da_reserve(background->shortcuts, script->reserve);
	for (size_t i = 0; i < script->count; i++) {
		struct obs_hotkey_background_shortcut *shortcut = da_push_back_new(background->shortcuts);
		shortcut->combo.key = (obs_key_t)(i + 1);
		shortcut->trigger = script->triggers[i] ? bstrdup(script->triggers[i]) : NULL;
		shortcut->bound = (i % 2) == 0;
	}
	world->array = background->shortcuts.array;
	return world;
}

struct obs_hotkeys_background *oracle_hotkey_background_clear_shortcuts_background(struct bcs_world *world);
struct obs_hotkeys_background *oracle_hotkey_background_clear_shortcuts_background(struct bcs_world *world)
{
	return &world->background;
}

/* Snapshot the background, then free the array (the triggers are the
 * clear's to free) and the world. */
void oracle_hotkey_background_clear_shortcuts_end(struct bcs_world *world, struct bcs_result *result);
void oracle_hotkey_background_clear_shortcuts_end(struct bcs_world *world, struct bcs_result *result)
{
	struct obs_hotkeys_background *background = &world->background;
	memset(result, 0, sizeof(*result));
	result->num = background->shortcuts.num;
	result->capacity = background->shortcuts.capacity;
	result->same_array = background->shortcuts.array == world->array;
	result->state = (uint32_t)background->state;
	result->flags = background->flags;
	result->app_id_kept = background->app_id == bcs_app_id;
	result->probe = background->probe;
	result->retry = background->retry;
	result->configure = background->configure;
	/* Anything still listed was not cleared: free it here so no test leaks. */
	for (size_t i = 0; i < background->shortcuts.num; i++)
		bfree(background->shortcuts.array[i].trigger);
	da_free(background->shortcuts);
	free(world);
}
