#include "libobs/build/libobs.pch.h"

/* The item and scene fields and the calls of obs_scene_reorder_items2(). The
 * Rust core runs them in the original's order; C keeps the items' and
 * scenes' layout (the list links included), the order array's check and the
 * static full_lock(), full_unlock(), obs_scene_addref(), signal_reorder(),
 * move_would_recurse(), move_active_child(), remove_group_transform(),
 * apply_group_transform(), resize_group(), sceneitems_check2(),
 * get_sceneitem_parent_group() and obs_sceneitem_move_hotkeys() of
 * obs-scene.c.h (later in this unity group; the scene's other paths call
 * most of them too), the scene references and the warning. The original in
 * the reference-only group reaches the static ones through the calls below,
 * which keep their signatures. */
static inline void full_lock(struct obs_scene *scene);
static inline void full_unlock(struct obs_scene *scene);
static inline void obs_scene_addref(obs_scene_t *scene);
static inline void signal_reorder(struct obs_scene_item *item);
static bool move_would_recurse(obs_scene_t *to, obs_sceneitem_t *item);
static void move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item);
static void remove_group_transform(obs_sceneitem_t *group, obs_sceneitem_t *item);
static void apply_group_transform(obs_sceneitem_t *item, obs_sceneitem_t *group);
static void resize_group(obs_sceneitem_t *group, bool scene_resize);
static int sceneitems_check2(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size);
static obs_sceneitem_t *get_sceneitem_parent_group(obs_scene_t *scene, obs_sceneitem_t *group_subitem);
static void obs_sceneitem_move_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item);

bool obs_scene_reorder_items2_is_group(obs_sceneitem_t *item);
obs_scene_t *obs_scene_reorder_items2_group_scene(obs_sceneitem_t *group);
obs_scene_t *obs_scene_reorder_items2_parent(obs_sceneitem_t *item);
bool obs_scene_reorder_items2_would_recurse(obs_scene_t *to, obs_sceneitem_t *item);
void obs_scene_reorder_items2_warn_recursion(obs_sceneitem_t *item, obs_sceneitem_t *group);
obs_scene_t *obs_scene_reorder_items2_get_ref(obs_scene_t *scene);
void obs_scene_reorder_items2_addref(obs_scene_t *scene);
void obs_scene_reorder_items2_release(obs_scene_t *scene);
void obs_scene_reorder_items2_lock(obs_scene_t *scene);
void obs_scene_reorder_items2_unlock(obs_scene_t *scene);
int obs_scene_reorder_items2_check(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size);
obs_sceneitem_t *obs_scene_reorder_items2_parent_group(obs_scene_t *scene, obs_sceneitem_t *group_subitem);
void obs_scene_reorder_items2_remove_transform(obs_sceneitem_t *group, obs_sceneitem_t *item);
obs_sceneitem_t *obs_scene_reorder_items2_first(obs_scene_t *scene);
void obs_scene_reorder_items2_set_first(obs_scene_t *scene, obs_sceneitem_t *item);
void obs_scene_reorder_items2_move_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item);
bool obs_scene_reorder_items2_scene_is_group(obs_scene_t *scene);
void obs_scene_reorder_items2_set_prev(obs_sceneitem_t *item, obs_sceneitem_t *prev);
void obs_scene_reorder_items2_set_next(obs_sceneitem_t *item, obs_sceneitem_t *next);
void obs_scene_reorder_items2_set_parent(obs_sceneitem_t *item, obs_scene_t *scene);
void obs_scene_reorder_items2_move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item);
void obs_scene_reorder_items2_apply_transform(obs_sceneitem_t *item, obs_sceneitem_t *group);
void obs_scene_reorder_items2_resize(obs_sceneitem_t *group, bool scene_resize);
void obs_scene_reorder_items2_signal(struct obs_scene_item *item);

bool obs_scene_reorder_items2_is_group(obs_sceneitem_t *item)
{
	return item->is_group;
}

obs_scene_t *obs_scene_reorder_items2_group_scene(obs_sceneitem_t *group)
{
	return group->source->context.data;
}

obs_scene_t *obs_scene_reorder_items2_parent(obs_sceneitem_t *item)
{
	return item->parent;
}

bool obs_scene_reorder_items2_would_recurse(obs_scene_t *to, obs_sceneitem_t *item)
{
	return move_would_recurse(to, item);
}

/* The original's warning, word for word. */
void obs_scene_reorder_items2_warn_recursion(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	blog(LOG_WARNING, "Not reordering: '%s' cannot go into group '%s', which it contains",
	     obs_source_get_name(item->source), obs_source_get_name(group->source));
}

obs_scene_t *obs_scene_reorder_items2_get_ref(obs_scene_t *scene)
{
	return obs_scene_get_ref(scene);
}

void obs_scene_reorder_items2_addref(obs_scene_t *scene)
{
	obs_scene_addref(scene);
}

void obs_scene_reorder_items2_release(obs_scene_t *scene)
{
	obs_scene_release(scene);
}

void obs_scene_reorder_items2_lock(obs_scene_t *scene)
{
	full_lock(scene);
}

void obs_scene_reorder_items2_unlock(obs_scene_t *scene)
{
	full_unlock(scene);
}

int obs_scene_reorder_items2_check(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size)
{
	return sceneitems_check2(scene, items, size);
}

obs_sceneitem_t *obs_scene_reorder_items2_parent_group(obs_scene_t *scene, obs_sceneitem_t *group_subitem)
{
	return get_sceneitem_parent_group(scene, group_subitem);
}

void obs_scene_reorder_items2_remove_transform(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	remove_group_transform(group, item);
}

obs_sceneitem_t *obs_scene_reorder_items2_first(obs_scene_t *scene)
{
	return scene->first_item;
}

void obs_scene_reorder_items2_set_first(obs_scene_t *scene, obs_sceneitem_t *item)
{
	scene->first_item = item;
}

void obs_scene_reorder_items2_move_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item)
{
	obs_sceneitem_move_hotkeys(parent, item);
}

bool obs_scene_reorder_items2_scene_is_group(obs_scene_t *scene)
{
	return obs_scene_is_group(scene);
}

void obs_scene_reorder_items2_set_prev(obs_sceneitem_t *item, obs_sceneitem_t *prev)
{
	item->prev = prev;
}

void obs_scene_reorder_items2_set_next(obs_sceneitem_t *item, obs_sceneitem_t *next)
{
	item->next = next;
}

void obs_scene_reorder_items2_set_parent(obs_sceneitem_t *item, obs_scene_t *scene)
{
	obs_scene_item_change_parent(item, scene);
}

void obs_scene_reorder_items2_move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item)
{
	move_active_child(from, to, item);
}

void obs_scene_reorder_items2_apply_transform(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	apply_group_transform(item, group);
}

void obs_scene_reorder_items2_resize(obs_sceneitem_t *group, bool scene_resize)
{
	resize_group(group, scene_resize);
}

void obs_scene_reorder_items2_signal(struct obs_scene_item *item)
{
	signal_reorder(item);
}
