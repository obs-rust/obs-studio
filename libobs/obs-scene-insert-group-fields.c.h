#include "libobs/build/libobs.pch.h"

/* The item and scene fields and the calls of obs_scene_insert_group(). The
 * Rust core runs them in the original's order; C keeps the items' and
 * scenes' layout (the list links included), group_info and the static
 * full_lock(), full_unlock(), detach_sceneitem(), create_id(),
 * obs_scene_add_internal(), move_active_child(), remove_group_transform(),
 * apply_group_transform() and resize_group() of obs-scene.c.h (later in this
 * unity group; the scene's other paths call them too), the canvas and scene
 * releases and the "item_add" signal's fixed calldata. The original in the
 * reference-only group reaches the static ones through the calls below,
 * which keep their signatures. */
extern const struct obs_source_info group_info;

static inline void full_lock(struct obs_scene *scene);
static inline void full_unlock(struct obs_scene *scene);
static inline void detach_sceneitem(struct obs_scene_item *item);
static inline obs_scene_t *create_id(obs_canvas_t *canvas, const char *id, const char *name);
static obs_sceneitem_t *obs_scene_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					       int64_t id);
static void move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item);
static void remove_group_transform(obs_sceneitem_t *group, obs_sceneitem_t *item);
static void apply_group_transform(obs_sceneitem_t *item, obs_sceneitem_t *group);
static void resize_group(obs_sceneitem_t *group, bool scene_resize);
void obs_sceneitem_set_visibility(struct obs_scene_item *item, bool vis);

bool obs_scene_insert_group_is_group(obs_sceneitem_t *item);
obs_canvas_t *obs_scene_insert_group_canvas(obs_scene_t *scene);
const char *obs_scene_insert_group_id(void);
obs_scene_t *obs_scene_insert_group_create_id(obs_canvas_t *canvas, const char *id, const char *name);
void obs_scene_insert_group_canvas_release(obs_canvas_t *canvas);
obs_source_t *obs_scene_insert_group_source(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_insert_group_add_internal(obs_scene_t *scene, obs_source_t *source,
						     obs_sceneitem_t *insert_after, int64_t id);
void obs_scene_insert_group_release(obs_scene_t *scene);
void obs_scene_insert_group_discard(obs_sceneitem_t *group);
void obs_scene_insert_group_item_release(obs_sceneitem_t *item);
void obs_scene_insert_group_lock(obs_scene_t *scene);
void obs_scene_insert_group_unlock(obs_scene_t *scene);
void obs_scene_insert_group_set_first(obs_scene_t *scene, obs_sceneitem_t *item);
void obs_scene_insert_group_remove_transform(obs_sceneitem_t *group, obs_sceneitem_t *item);
void obs_scene_insert_group_update_transform(obs_sceneitem_t *item);
void obs_scene_insert_group_detach(obs_sceneitem_t *item);
void obs_scene_insert_group_set_next(obs_sceneitem_t *item, obs_sceneitem_t *next);
void obs_scene_insert_group_set_prev(obs_sceneitem_t *item, obs_sceneitem_t *prev);
void obs_scene_insert_group_move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item);
void obs_scene_insert_group_apply_transform(obs_sceneitem_t *item, obs_sceneitem_t *group);
void obs_scene_insert_group_resize(obs_sceneitem_t *group, bool scene_resize);
void obs_scene_insert_group_signal_add(obs_scene_t *scene, obs_sceneitem_t *item);

bool obs_scene_insert_group_is_group(obs_sceneitem_t *item)
{
	return item->is_group;
}

obs_canvas_t *obs_scene_insert_group_canvas(obs_scene_t *scene)
{
	return obs_source_get_canvas(scene->source);
}

const char *obs_scene_insert_group_id(void)
{
	return group_info.id;
}

obs_scene_t *obs_scene_insert_group_create_id(obs_canvas_t *canvas, const char *id, const char *name)
{
	return create_id(canvas, id, name);
}

void obs_scene_insert_group_canvas_release(obs_canvas_t *canvas)
{
	obs_canvas_release(canvas);
}

obs_source_t *obs_scene_insert_group_source(obs_scene_t *scene)
{
	return scene->source;
}

obs_sceneitem_t *obs_scene_insert_group_add_internal(obs_scene_t *scene, obs_source_t *source,
						     obs_sceneitem_t *insert_after, int64_t id)
{
	return obs_scene_add_internal(scene, source, insert_after, id);
}

void obs_scene_insert_group_release(obs_scene_t *scene)
{
	obs_scene_release(scene);
}

/* obs_sceneitem_remove_internal() for a group item whose "item_add" was not
 * signalled: without its signals (#7739). A new item is not selected and has
 * no transitions. The Rust caller marks it removed first, in the item's
 * state (#7704). */
void obs_scene_insert_group_discard(obs_sceneitem_t *group)
{
	obs_sceneitem_set_visibility(group, false);
	detach_sceneitem(group);
}

void obs_scene_insert_group_item_release(obs_sceneitem_t *item)
{
	obs_sceneitem_release(item);
}

void obs_scene_insert_group_lock(obs_scene_t *scene)
{
	full_lock(scene);
}

void obs_scene_insert_group_unlock(obs_scene_t *scene)
{
	full_unlock(scene);
}

void obs_scene_insert_group_set_first(obs_scene_t *scene, obs_sceneitem_t *item)
{
	scene->first_item = item;
}

void obs_scene_insert_group_remove_transform(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	remove_group_transform(group, item);
}

void obs_scene_insert_group_update_transform(obs_sceneitem_t *item)
{
	update_item_transform(item, false);
}

void obs_scene_insert_group_detach(obs_sceneitem_t *item)
{
	detach_sceneitem(item);
}

void obs_scene_insert_group_set_next(obs_sceneitem_t *item, obs_sceneitem_t *next)
{
	item->next = next;
}

void obs_scene_insert_group_set_prev(obs_sceneitem_t *item, obs_sceneitem_t *prev)
{
	item->prev = prev;
}

void obs_scene_insert_group_move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item)
{
	move_active_child(from, to, item);
}

void obs_scene_insert_group_apply_transform(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	apply_group_transform(item, group);
}

void obs_scene_insert_group_resize(obs_sceneitem_t *group, bool scene_resize)
{
	resize_group(group, scene_resize);
}

/* The original's "item_add", word for word. */
void obs_scene_insert_group_signal_add(obs_scene_t *scene, obs_sceneitem_t *item)
{
	struct calldata params;
	uint8_t stack[128];

	calldata_init_fixed(&params, stack, sizeof(stack));
	calldata_set_ptr(&params, "scene", scene);
	calldata_set_ptr(&params, "item", item);
	signal_handler_signal(scene->source->context.signals, "item_add", &params);
}
