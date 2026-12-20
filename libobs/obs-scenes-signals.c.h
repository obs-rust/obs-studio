#include "libobs/build/libobs.pch.h"

/* signal_reorder() and signal_refresh(), moved verbatim out of obs-scene.c.h
 * (#7355): the "reorder" signal of an item's parent scene and the "refresh"
 * signal of a scene, each over a fixed calldata that signal_parent() (static
 * in obs-scene.c.h, earlier in this unity group) fills with the scene. */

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
