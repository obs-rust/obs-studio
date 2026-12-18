#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_remove_all_items(), which the static
 * remove_all_items() of obs-scenes-remove-all-items-fields.c.h calls: the
 * original static of obs-scenes-remove-all-items.c.h, later in this group
 * (#7184). The hybrid's is the Rust one.
 *
 * The original names the file-local item list type and three statics of
 * obs-scene.c.h, which is in another group: this group repeats the type and
 * forwards the three to the live adapter, which calls them, so the original
 * runs the same code as before. */
typedef DARRAY(struct obs_scene_item *) obs_scene_item_ptr_array_t;

void obs_scene_remove_all_items(obs_scene_t *scene);
void obs_scene_remove_all_items_full_lock(obs_scene_t *scene);
void obs_scene_remove_all_items_full_unlock(obs_scene_t *scene);
void obs_scene_remove_all_items_remove_internal(obs_sceneitem_t *item);

static inline void full_lock(struct obs_scene *scene)
{
	obs_scene_remove_all_items_full_lock(scene);
}

static inline void full_unlock(struct obs_scene *scene)
{
	obs_scene_remove_all_items_full_unlock(scene);
}

static inline void obs_sceneitem_remove_internal(obs_sceneitem_t *item)
{
	obs_scene_remove_all_items_remove_internal(item);
}

static void remove_all_items(struct obs_scene *scene);

void obs_scene_remove_all_items(obs_scene_t *scene)
{
	remove_all_items(scene);
}
