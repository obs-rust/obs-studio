#include "libobs/build/libobs.pch.h"

/* The two steps of obs_scene_add(). The Rust core runs them in the original's
 * order; C keeps obs_scene_add_internal(), static in obs-scene.c.h (later in
 * this unity group; obs_scene_add_group2(), obs_scene_insert_group2() and
 * scene_load_item() call it too), and the "item_add" signal's fixed calldata
 * and routing through the scene's source, so no layout is mirrored. The
 * original in the reference-only group reaches obs_scene_add_internal()
 * through obs_scene_add_attach(). */
static obs_sceneitem_t *obs_scene_add_internal(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
					       int64_t id);

obs_sceneitem_t *obs_scene_add_attach(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
				      int64_t id);
void obs_scene_add_signal(obs_scene_t *scene, obs_sceneitem_t *item);
void obs_scene_add_release(obs_sceneitem_t *item);

obs_sceneitem_t *obs_scene_add_attach(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
				      int64_t id)
{
	return obs_scene_add_internal(scene, source, insert_after, id);
}

void obs_scene_add_signal(obs_scene_t *scene, obs_sceneitem_t *item)
{
	struct calldata params;
	uint8_t stack[128];

	calldata_init_fixed(&params, stack, sizeof(stack));
	calldata_set_ptr(&params, "scene", scene);
	calldata_set_ptr(&params, "item", item);
	signal_handler_signal(scene->source->context.signals, "item_add", &params);
}

/* The reference the Rust obs_scene_add_internal() gives its caller (#7740). */
void obs_scene_add_release(obs_sceneitem_t *item)
{
	obs_sceneitem_release(item);
}
