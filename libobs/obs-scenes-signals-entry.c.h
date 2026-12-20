#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_signal_reorder_run() and
 * obs_scene_signal_refresh_run(), which the static signal_reorder() and
 * signal_refresh() of obs-scenes-signals-fields.c.h call: the original
 * statics of obs-scenes-signals.c.h, later in this group (#7355). The
 * hybrid's are the Rust ones. */
void obs_scene_signal_reorder_run(struct obs_scene_item *item);
void obs_scene_signal_refresh_run(obs_scene_t *scene);

static inline void signal_reorder(struct obs_scene_item *item);
static inline void signal_refresh(obs_scene_t *scene);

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
