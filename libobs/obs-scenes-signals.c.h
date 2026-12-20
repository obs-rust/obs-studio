#include "libobs/build/libobs.pch.h"

/* signal_reorder() and signal_refresh(), moved verbatim out of obs-scene.c.h
 * (#7355): the "reorder" signal of an item's parent scene and the "refresh"
 * signal of a scene, each over a fixed calldata that signal_parent() fills
 * with the scene. Kept for the C reference (group
 * libobs.ported-scenes-signals), where obs-scenes-signals-entry.c.h gives
 * them the obs_scene_signal_reorder_run() and obs_scene_signal_refresh_run()
 * symbols and signal_parent(). The hybrid runs the Rust port
 * (obs-scene::scene_signals) over obs-scenes-signals-fields.c.h, whose
 * static wrappers keep the names for the adapters of the core-source group. */

static void signal_parent(obs_scene_t *parent, const char *command, calldata_t *params);

static inline void signal_reorder(struct obs_scene_item *item)
{
	const char *command = NULL;
	struct calldata params;
	uint8_t stack[128];

	command = "reorder";

	calldata_init_fixed(&params, stack, sizeof(stack));
	signal_parent(item->parent, command, &params);
}

static inline void signal_refresh(obs_scene_t *scene)
{
	const char *command = NULL;
	struct calldata params;
	uint8_t stack[128];

	command = "refresh";

	calldata_init_fixed(&params, stack, sizeof(stack));
	signal_parent(scene, command, &params);
}
