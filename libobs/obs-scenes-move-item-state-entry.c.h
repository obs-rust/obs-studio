#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_move_active_child_run() and
 * obs_sceneitem_move_hotkeys_run(), which the statics of
 * obs-scenes-move-item-state-fields.c.h call: the original statics of
 * obs-scenes-move-item-state.c.h, later in this group (#7287). The hybrid's
 * are the Rust ones. The original's init_hotkeys(), static in obs-scene.c.h's
 * group, forwards to the live adapter, which calls it, so the original runs
 * the same code as before. */
void obs_scene_move_active_child_run(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item);
void obs_sceneitem_move_hotkeys_run(obs_scene_t *parent, obs_sceneitem_t *item);

void obs_scene_move_item_state_init_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item, const char *name);

static void init_hotkeys(obs_scene_t *scene, obs_sceneitem_t *item, const char *name)
{
	obs_scene_move_item_state_init_hotkeys(scene, item, name);
}

static void move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item);
static void obs_sceneitem_move_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item);

void obs_scene_move_active_child_run(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item)
{
	move_active_child(from, to, item);
}

void obs_sceneitem_move_hotkeys_run(obs_scene_t *parent, obs_sceneitem_t *item)
{
	obs_sceneitem_move_hotkeys(parent, item);
}
