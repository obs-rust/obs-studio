#include "libobs/build/libobs.pch.h"

/* One original operation per adapter for the Rust obs_sceneitem_set_visible()
 * (#5733); the decisions and their order are Rust's. signal_parent() and
 * source_has_audio() stay static in obs-scene.c.h in this unity group. The C
 * reference's obs-scene-item-set-visible-support.c.h forwards
 * source_has_audio() here. */
static void signal_parent(obs_scene_t *parent, const char *command, calldata_t *params);
static inline bool source_has_audio(obs_source_t *source);
void obs_sceneitem_set_visibility(struct obs_scene_item *item, bool vis);

typedef bool (*obs_sceneitem_set_visible_child_fn)(obs_scene_t *scene, obs_sceneitem_t *item, void *param);
uint64_t obs_sceneitem_set_visible_now(void);
bool obs_sceneitem_set_visible_user_visible(obs_sceneitem_t *item);
void obs_sceneitem_set_visible_store_user_visible(obs_sceneitem_t *item, bool visible);
void obs_sceneitem_set_visible_transition(obs_sceneitem_t *item, bool visible);
bool obs_sceneitem_set_visible_is_group(obs_sceneitem_t *item);
void obs_sceneitem_set_visible_enum_group(obs_sceneitem_t *item, obs_sceneitem_set_visible_child_fn callback,
					  void *param);
bool obs_sceneitem_set_visible_child_visible(obs_sceneitem_t *item);
long obs_sceneitem_set_visible_inc_refs(obs_sceneitem_t *item);
void obs_sceneitem_set_visible_dec_refs(obs_sceneitem_t *item);
bool obs_sceneitem_set_visible_add_active_child(obs_scene_t *scene, obs_sceneitem_t *item);
void obs_sceneitem_set_visible_signal(obs_scene_t *scene, obs_sceneitem_t *item, bool visible);
bool obs_sceneitem_set_visible_source_has_audio(obs_source_t *source);
void obs_sceneitem_set_visible_push_action(obs_sceneitem_t *item, bool visible, uint64_t timestamp);
void obs_sceneitem_set_visible_apply(obs_sceneitem_t *item, bool visible);

uint64_t obs_sceneitem_set_visible_now(void)
{
	return os_gettime_ns();
}

bool obs_sceneitem_set_visible_user_visible(obs_sceneitem_t *item)
{
	return os_atomic_load_bool(&item->user_visible);
}

void obs_sceneitem_set_visible_store_user_visible(obs_sceneitem_t *item, bool visible)
{
	os_atomic_set_bool(&item->user_visible, visible);
}

void obs_sceneitem_set_visible_transition(obs_sceneitem_t *item, bool visible)
{
	obs_sceneitem_do_transition(item, visible);
}

bool obs_sceneitem_set_visible_is_group(obs_sceneitem_t *item)
{
	return obs_sceneitem_is_group(item);
}

void obs_sceneitem_set_visible_enum_group(obs_sceneitem_t *item, obs_sceneitem_set_visible_child_fn callback,
					  void *param)
{
	obs_sceneitem_group_enum_items(item, callback, param);
}

bool obs_sceneitem_set_visible_child_visible(obs_sceneitem_t *item)
{
	return obs_sceneitem_visible(item);
}

long obs_sceneitem_set_visible_inc_refs(obs_sceneitem_t *item)
{
	return os_atomic_inc_long(&item->active_refs);
}

void obs_sceneitem_set_visible_dec_refs(obs_sceneitem_t *item)
{
	os_atomic_dec_long(&item->active_refs);
}

bool obs_sceneitem_set_visible_add_active_child(obs_scene_t *scene, obs_sceneitem_t *item)
{
	return obs_source_add_active_child(scene->source, item->source);
}

void obs_sceneitem_set_visible_signal(obs_scene_t *scene, obs_sceneitem_t *item, bool visible)
{
	struct calldata cd;
	uint8_t stack[256];

	calldata_init_fixed(&cd, stack, sizeof(stack));
	calldata_set_ptr(&cd, "item", item);
	calldata_set_bool(&cd, "visible", visible);

	signal_parent(scene, "item_visible", &cd);
}

bool obs_sceneitem_set_visible_source_has_audio(obs_source_t *source)
{
	return source_has_audio(source);
}

void obs_sceneitem_set_visible_push_action(obs_sceneitem_t *item, bool visible, uint64_t timestamp)
{
	struct item_action action = {.visible = visible, .timestamp = timestamp};

	pthread_mutex_lock(&item->actions_mutex);
	da_push_back(item->audio_actions, &action);
	pthread_mutex_unlock(&item->actions_mutex);
}

void obs_sceneitem_set_visible_apply(obs_sceneitem_t *item, bool visible)
{
	obs_sceneitem_set_visibility(item, visible);
}
