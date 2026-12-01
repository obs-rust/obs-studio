#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_transition_stop(), the "transition_stop" handler that
 * obs_sceneitem_do_transition() in obs-scene.c.h connects on an item's show or
 * hide transition with the scene's source as its data, moved verbatim from
 * obs-scene.c.h (#6031). */
void obs_sceneitem_transition_stop(void *data, calldata_t *calldata);
void obs_sceneitem_transition_stop(void *data, calldata_t *calldata)
{
	obs_source_t *parent = data;
	obs_source_t *transition;
	calldata_get_ptr(calldata, "source", &transition);
	obs_source_remove_active_child(parent, transition);
	signal_handler_t *sh = obs_source_get_signal_handler(transition);
	if (sh)
		signal_handler_disconnect(sh, "transition_stop", obs_sceneitem_transition_stop, parent);
}
