#include "libobs/build/libobs.pch.h"

/* The item fields and libobs calls of obs_sceneitem_do_transition(). The
 * Rust core runs them in the original's order; C keeps the item's layout,
 * scene_transition_active() (static in obs-scene.c.h, earlier in this unity
 * group) and the "transition_stop" connect, which names
 * obs_sceneitem_transition_stop as the original does. The original in the
 * reference-only group reaches scene_transition_active() through
 * obs_sceneitem_do_transition_running(). */
obs_source_t *obs_sceneitem_do_transition_slot(obs_sceneitem_t *item, bool show);
bool obs_sceneitem_do_transition_running(obs_source_t *transition);
void obs_sceneitem_do_transition_force_stop(obs_source_t *transition);
void obs_sceneitem_do_transition_clear(obs_source_t *transition);
obs_source_t *obs_sceneitem_do_transition_get(obs_sceneitem_t *item, bool visible);
uint32_t obs_sceneitem_do_transition_duration(obs_sceneitem_t *item, bool visible);
obs_source_t *obs_sceneitem_do_transition_source(obs_sceneitem_t *item);
uint32_t obs_sceneitem_do_transition_width(obs_source_t *source);
uint32_t obs_sceneitem_do_transition_height(obs_source_t *source);
void obs_sceneitem_do_transition_set_size(obs_source_t *transition, uint32_t cx, uint32_t cy);
void obs_sceneitem_do_transition_center(obs_source_t *transition);
void obs_sceneitem_do_transition_scale_aspect(obs_source_t *transition);
obs_source_t *obs_sceneitem_do_transition_parent(obs_sceneitem_t *item);
void obs_sceneitem_do_transition_add_child(obs_source_t *parent, obs_source_t *transition);
signal_handler_t *obs_sceneitem_do_transition_handler(obs_source_t *transition);
void obs_sceneitem_do_transition_connect(signal_handler_t *sh, obs_source_t *parent);
void obs_sceneitem_do_transition_set(obs_source_t *transition, obs_source_t *source);
void obs_sceneitem_do_transition_start(obs_source_t *transition, uint32_t duration, obs_source_t *dest);
void obs_sceneitem_transition_stop(void *data, calldata_t *calldata);

obs_source_t *obs_sceneitem_do_transition_slot(obs_sceneitem_t *item, bool show)
{
	return show ? item->show_transition : item->hide_transition;
}

bool obs_sceneitem_do_transition_running(obs_source_t *transition)
{
	return scene_transition_active(transition);
}

void obs_sceneitem_do_transition_force_stop(obs_source_t *transition)
{
	obs_transition_force_stop(transition);
}

void obs_sceneitem_do_transition_clear(obs_source_t *transition)
{
	obs_transition_clear(transition);
}

obs_source_t *obs_sceneitem_do_transition_get(obs_sceneitem_t *item, bool visible)
{
	return obs_sceneitem_get_transition(item, visible);
}

uint32_t obs_sceneitem_do_transition_duration(obs_sceneitem_t *item, bool visible)
{
	return obs_sceneitem_get_transition_duration(item, visible);
}

obs_source_t *obs_sceneitem_do_transition_source(obs_sceneitem_t *item)
{
	return item->source;
}

uint32_t obs_sceneitem_do_transition_width(obs_source_t *source)
{
	return obs_source_get_width(source);
}

uint32_t obs_sceneitem_do_transition_height(obs_source_t *source)
{
	return obs_source_get_height(source);
}

void obs_sceneitem_do_transition_set_size(obs_source_t *transition, uint32_t cx, uint32_t cy)
{
	obs_transition_set_size(transition, cx, cy);
}

void obs_sceneitem_do_transition_center(obs_source_t *transition)
{
	obs_transition_set_alignment(transition, OBS_ALIGN_CENTER);
}

void obs_sceneitem_do_transition_scale_aspect(obs_source_t *transition)
{
	obs_transition_set_scale_type(transition, OBS_TRANSITION_SCALE_ASPECT);
}

obs_source_t *obs_sceneitem_do_transition_parent(obs_sceneitem_t *item)
{
	obs_scene_t *scene = obs_sceneitem_get_scene(item);
	return obs_scene_get_source(scene);
}

void obs_sceneitem_do_transition_add_child(obs_source_t *parent, obs_source_t *transition)
{
	obs_source_add_active_child(parent, transition);
}

signal_handler_t *obs_sceneitem_do_transition_handler(obs_source_t *transition)
{
	return obs_source_get_signal_handler(transition);
}

void obs_sceneitem_do_transition_connect(signal_handler_t *sh, obs_source_t *parent)
{
	signal_handler_connect(sh, "transition_stop", obs_sceneitem_transition_stop, parent);
}

void obs_sceneitem_do_transition_set(obs_source_t *transition, obs_source_t *source)
{
	obs_transition_set(transition, source);
}

void obs_sceneitem_do_transition_start(obs_source_t *transition, uint32_t duration, obs_source_t *dest)
{
	obs_transition_start(transition, OBS_TRANSITION_MODE_AUTO, duration, dest);
}
