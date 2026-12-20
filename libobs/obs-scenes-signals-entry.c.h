#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_signal_reorder_run(),
 * obs_scene_signal_refresh_run() and obs_scene_signal_item_remove_run(),
 * which the static signal_reorder(), signal_refresh() and
 * signal_item_remove() of obs-scenes-signals-fields.c.h call: the original
 * statics of obs-scenes-signals.c.h, later in this group (#7355, #7357). The
 * hybrid's are the Rust ones. */
void obs_scene_signal_reorder_run(struct obs_scene_item *item);
void obs_scene_signal_refresh_run(obs_scene_t *scene);
void obs_scene_signal_item_remove_run(struct obs_scene *parent, struct obs_scene_item *item);

static inline void signal_reorder(struct obs_scene_item *item);
static inline void signal_refresh(obs_scene_t *scene);
static inline void signal_item_remove(struct obs_scene *parent, struct obs_scene_item *item);

/* Reference-only copy of the original translation-unit-local signal helper
 * of obs-scene.c.h, which the originals call. */
static void signal_parent(obs_scene_t *parent, const char *command, calldata_t *params)
{
	calldata_set_ptr(params, "scene", parent);
	signal_handler_signal(parent->source->context.signals, command, params);
}

void obs_scene_signal_reorder_run(struct obs_scene_item *item)
{
	signal_reorder(item);
}

void obs_scene_signal_refresh_run(obs_scene_t *scene)
{
	signal_refresh(scene);
}

void obs_scene_signal_item_remove_run(struct obs_scene *parent, struct obs_scene_item *item)
{
	signal_item_remove(parent, item);
}
