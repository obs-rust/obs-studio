#include "libobs/build/libobs.pch.h"

/* detach_sceneitem() and attach_sceneitem(), moved verbatim out of
 * obs-scene.c.h (#7338): unlink an item from its parent scene's item list,
 * and link it into a scene's list after an item (or at the bottom). The
 * reorder, group add/remove, ungroup, insert-group and remove adapters reach
 * them through their declarations. */
static inline void detach_sceneitem(struct obs_scene_item *item)
{
	if (item->prev)
		item->prev->next = item->next;
	else
		item->parent->first_item = item->next;

	if (item->next)
		item->next->prev = item->prev;

	item->parent = NULL;
}

static inline void attach_sceneitem(struct obs_scene *parent, struct obs_scene_item *item, struct obs_scene_item *prev)
{
	item->prev = prev;
	item->parent = parent;

	if (prev) {
		item->next = prev->next;
		if (prev->next)
			prev->next->prev = item;
		prev->next = item;
	} else {
		item->next = parent->first_item;
		if (parent->first_item)
			parent->first_item->prev = item;
		parent->first_item = item;
	}
}
