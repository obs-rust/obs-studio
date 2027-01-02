/* The scene and item steps the Rust obs_scene_enum_items() asks of libobs
 * (libobs/obs-scene-enum-items-fields.c.h). In the oracle library they have
 * one definition each (oracle/scene_enum_items.c), which hands every call to
 * the probe running on this thread: the canvas-move probe
 * (oracle/canvas_move.c), the group-enumeration probe
 * (oracle/scene_group_enum.c) or the enumeration's own parity probe. Each
 * probe's getter answers NULL while it is not running. The removed flag is
 * not a step: the export reads it from the item's state, or without one
 * from the item (#7704). */
#pragma once

#include "obs.h"

struct oracle_scene_enum_ops {
	void (*lock)(obs_scene_t *scene);
	void (*unlock)(obs_scene_t *scene);
	obs_sceneitem_t *(*first)(obs_scene_t *scene);
	obs_sceneitem_t *(*next)(obs_sceneitem_t *item);
	void (*addref)(obs_sceneitem_t *item);
	void (*release)(obs_sceneitem_t *item);
	/* NULL: the probe's scenes have no generation, so the enumeration gets
	 * a new one each time and always walks the list. */
	int64_t (*generation)(obs_scene_t *scene);
};

const struct oracle_scene_enum_ops *oracle_canvas_move_enum_ops(void);
const struct oracle_scene_enum_ops *oracle_group_enum_enum_ops(void);
