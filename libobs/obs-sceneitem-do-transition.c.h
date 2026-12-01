#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_do_transition() and its helper stop_item_transition(), moved
 * verbatim from obs-scene.c.h (#6037); the C reference compiles them in their
 * own group. scene_transition_active() is static in obs-scene.c.h, in
 * libobs.core-source, which obs-sceneitem-do-transition-fields.c.h hands
 * over. */
bool obs_sceneitem_do_transition_running(obs_source_t *transition);

#define scene_transition_active obs_sceneitem_do_transition_running

/* The "transition_stop" handler obs_sceneitem_do_transition() connects, in
 * obs-sceneitem-transition-stop.c.h (#6031). */
void obs_sceneitem_transition_stop(void *data, calldata_t *calldata);

/* Stop a running item transition for good. The transition_stop signal takes it
 * out of the scene's active children while it still holds its sources; the
 * transition must then stop running too, or the scene's active tree would
 * still list it and deactivate it a second time. */
static void stop_item_transition(obs_source_t *transition)
{
	if (!scene_transition_active(transition))
		return;
	obs_transition_force_stop(transition);
	obs_transition_clear(transition);
}

void obs_sceneitem_do_transition(obs_sceneitem_t *item, bool visible)
{
	if (!item)
		return;

	stop_item_transition(item->show_transition);
	stop_item_transition(item->hide_transition);

	obs_source_t *transition = obs_sceneitem_get_transition(item, visible);
	if (!transition)
		return;

	uint32_t duration = obs_sceneitem_get_transition_duration(item, visible);

	const uint32_t cx = obs_source_get_width(item->source);
	const uint32_t cy = obs_source_get_height(item->source);
	obs_transition_set_size(transition, cx, cy);
	obs_transition_set_alignment(transition, OBS_ALIGN_CENTER);
	obs_transition_set_scale_type(transition, OBS_TRANSITION_SCALE_ASPECT);

	if (duration == 0)
		duration = 300;

	obs_scene_t *scene = obs_sceneitem_get_scene(item);
	obs_source_t *parent = obs_scene_get_source(scene);
	obs_source_add_active_child(parent, transition);

	signal_handler_t *sh = obs_source_get_signal_handler(transition);
	if (sh)
		signal_handler_connect(sh, "transition_stop", obs_sceneitem_transition_stop, parent);

	if (!visible) {
		obs_transition_set(transition, item->source);
		obs_transition_start(transition, OBS_TRANSITION_MODE_AUTO, duration, NULL);
	} else {
		obs_transition_set(transition, NULL);
		obs_transition_start(transition, OBS_TRANSITION_MODE_AUTO, duration, item->source);
	}
}

#undef scene_transition_active
