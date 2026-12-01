#include "libobs/build/libobs.pch.h"

/* obs_scene_add(), moved verbatim from obs-scene.c.h (#6041); the C reference
 * compiles it in its own group. obs_scene_add_internal() is static in
 * obs-scene.c.h, in libobs.core-source, which obs-scene-add-fields.c.h hands
 * over. */
obs_sceneitem_t *obs_scene_add_attach(obs_scene_t *scene, obs_source_t *source, obs_sceneitem_t *insert_after,
				      int64_t id);

#define obs_scene_add_internal obs_scene_add_attach

obs_sceneitem_t *obs_scene_add(obs_scene_t *scene, obs_source_t *source)
{
	obs_sceneitem_t *item = obs_scene_add_internal(scene, source, NULL, 0);
	struct calldata params;
	uint8_t stack[128];

	if (!item)
		return NULL;

	calldata_init_fixed(&params, stack, sizeof(stack));
	calldata_set_ptr(&params, "scene", scene);
	calldata_set_ptr(&params, "item", item);
	signal_handler_signal(scene->source->context.signals, "item_add", &params);
	return item;
}

#undef obs_scene_add_internal
