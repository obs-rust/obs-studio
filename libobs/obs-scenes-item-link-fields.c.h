#include "libobs/build/libobs.pch.h"

/* The fields of detach_sceneitem() and attach_sceneitem() (#7338), which the
 * Rust obs_scene_item_detach_run() and obs_scene_item_attach_run() read and
 * write in the original's order; C keeps the items' prev, next and parent
 * and the scenes' first_item, so no layout is mirrored. Hidden in libobs:
 * not EXPORT.
 *
 * Both stay static here for the files of this unity group that declare them:
 * obs-scene.c.h, obs-scene-item-set-order-fields.c.h and
 * obs-scene-insert-group-fields.c.h, which the set-order, insert-group, group
 * add/remove, ungroup and remove-internal adapters reach them through. The C
 * reference's obs-scenes-item-link-entry.c.h gives the originals the same
 * symbols. */
void obs_scene_item_detach_run(struct obs_scene_item *item);
void obs_scene_item_attach_run(struct obs_scene *parent, struct obs_scene_item *item, struct obs_scene_item *prev);

struct obs_scene_item *obs_scene_item_link_prev(const struct obs_scene_item *item);
struct obs_scene_item *obs_scene_item_link_next(const struct obs_scene_item *item);
struct obs_scene *obs_scene_item_link_parent(const struct obs_scene_item *item);
struct obs_scene_item *obs_scene_item_link_first_item(const struct obs_scene *scene);
void obs_scene_item_link_set_prev(struct obs_scene_item *item, struct obs_scene_item *prev);
void obs_scene_item_link_set_next(struct obs_scene_item *item, struct obs_scene_item *next);
void obs_scene_item_link_set_parent(struct obs_scene_item *item, struct obs_scene *parent);
void obs_scene_item_link_set_first_item(struct obs_scene *scene, struct obs_scene_item *item);

static inline void detach_sceneitem(struct obs_scene_item *item)
{
	obs_scene_item_detach_run(item);
}

static inline void attach_sceneitem(struct obs_scene *parent, struct obs_scene_item *item, struct obs_scene_item *prev)
{
	obs_scene_item_attach_run(parent, item, prev);
}

struct obs_scene_item *obs_scene_item_link_prev(const struct obs_scene_item *item)
{
	return item->prev;
}

struct obs_scene_item *obs_scene_item_link_next(const struct obs_scene_item *item)
{
	return item->next;
}

struct obs_scene *obs_scene_item_link_parent(const struct obs_scene_item *item)
{
	return item->parent;
}

struct obs_scene_item *obs_scene_item_link_first_item(const struct obs_scene *scene)
{
	return scene->first_item;
}

void obs_scene_item_link_set_prev(struct obs_scene_item *item, struct obs_scene_item *prev)
{
	item->prev = prev;
}

void obs_scene_item_link_set_next(struct obs_scene_item *item, struct obs_scene_item *next)
{
	item->next = next;
}

void obs_scene_item_link_set_parent(struct obs_scene_item *item, struct obs_scene *parent)
{
	obs_scene_item_change_parent(item, parent);
}

void obs_scene_item_link_set_first_item(struct obs_scene *scene, struct obs_scene_item *item)
{
	scene->first_item = item;
}
