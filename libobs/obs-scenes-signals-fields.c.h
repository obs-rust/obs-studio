#include "libobs/build/libobs.pch.h"

/* The reads and the signals of signal_reorder() and signal_refresh() (#7355)
 * and signal_item_remove() (#7357), which the Rust
 * obs_scene_signal_reorder_run(), obs_scene_signal_refresh_run() and
 * obs_scene_signal_item_remove_run() run over; C keeps the item's parent
 * field, the fixed calldata on its own stack, its "item" entry and
 * signal_parent() (static in obs-scene.c.h, earlier in this unity group), so
 * no layout is mirrored.
 * Hidden in libobs: not EXPORT.
 *
 * The statics stay here for the adapters of this unity group that declare
 * them. The C reference's obs-scenes-signals-entry.c.h gives the originals
 * the same symbols. */
void obs_scene_signal_reorder_run(struct obs_scene_item *item);
void obs_scene_signal_refresh_run(obs_scene_t *scene);
void obs_scene_signal_item_remove_run(struct obs_scene *parent, struct obs_scene_item *item);

obs_scene_t *obs_scene_signals_parent(struct obs_scene_item *item);
void obs_scene_signals_signal_parent(obs_scene_t *scene, const char *command);
void obs_scene_signals_signal_parent_item(obs_scene_t *scene, const char *command, struct obs_scene_item *item);

static void signal_parent(obs_scene_t *parent, const char *command, calldata_t *params);

static inline void signal_reorder(struct obs_scene_item *item)
{
	obs_scene_signal_reorder_run(item);
}

static inline void signal_refresh(obs_scene_t *scene)
{
	obs_scene_signal_refresh_run(scene);
}

static inline void signal_item_remove(struct obs_scene *parent, struct obs_scene_item *item)
{
	obs_scene_signal_item_remove_run(parent, item);
}

obs_scene_t *obs_scene_signals_parent(struct obs_scene_item *item)
{
	return item->parent;
}

void obs_scene_signals_signal_parent(obs_scene_t *scene, const char *command)
{
	struct calldata params;
	uint8_t stack[128];

	calldata_init_fixed(&params, stack, sizeof(stack));
	signal_parent(scene, command, &params);
}

void obs_scene_signals_signal_parent_item(obs_scene_t *scene, const char *command, struct obs_scene_item *item)
{
	struct calldata params;
	uint8_t stack[128];

	calldata_init_fixed(&params, stack, sizeof(stack));
	calldata_set_ptr(&params, "item", item);

	signal_parent(scene, command, &params);
}
