#include "libobs/build/libobs.pch.h"

/* obs_scene_insert_group(), moved verbatim from obs-scene.c.h (#6058); the C
 * reference compiles it in its own group. It sorts before obs-scene.c.h in
 * libobs.core-source, so it declares the static helpers and group_info it
 * calls there. */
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

obs_sceneitem_t *obs_scene_insert_group(obs_scene_t *scene, const char *name, obs_sceneitem_t **items, size_t count)
{
	if (!scene)
		return NULL;

	/* don't allow groups or sub-items of other groups */
	for (size_t i = count; i > 0; i--) {
		obs_sceneitem_t *item = items[i - 1];
		if (item->parent != scene || item->is_group)
			return NULL;
	}

	obs_canvas_t *canvas = obs_weak_canvas_get_canvas(scene->source->canvas);
	obs_scene_t *sub_scene = create_id(canvas, group_info.id, name);
	obs_canvas_release(canvas);

	obs_sceneitem_t *last_item = items && count ? items[count - 1] : NULL;
	obs_sceneitem_t *item = obs_scene_add_internal(scene, sub_scene->source, last_item, 0);

	if (!items || !count) {
		obs_scene_release(sub_scene);
		return item;
	}

	/* ------------------------- */

	full_lock(scene);
	full_lock(sub_scene);
	sub_scene->first_item = items[0];

	for (size_t i = count; i > 0; i--) {
		size_t idx = i - 1;
		remove_group_transform(item, items[idx]);
		detach_sceneitem(items[idx]);
	}
	for (size_t i = 0; i < count; i++) {
		size_t idx = i;
		if (idx != (count - 1)) {
			size_t next_idx = idx + 1;
			items[idx]->next = items[next_idx];
			items[next_idx]->prev = items[idx];
		} else {
			items[idx]->next = NULL;
		}
		items[idx]->parent = sub_scene;
		move_active_child(scene, sub_scene, items[idx]);
		apply_group_transform(items[idx], item);
	}
	items[0]->prev = NULL;
	resize_group(item, false);
	full_unlock(sub_scene);
	full_unlock(scene);

	struct calldata params;
	uint8_t stack[128];

	calldata_init_fixed(&params, stack, sizeof(stack));
	calldata_set_ptr(&params, "scene", scene);
	calldata_set_ptr(&params, "item", item);
	signal_handler_signal(scene->source->context.signals, "item_add", &params);

	/* ------------------------- */

	obs_scene_release(sub_scene);
	return item;
}
