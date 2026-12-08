#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-scene.c.h that the original
 * obs_sceneitem_set_visible() calls, for the C reference's isolated group
 * libobs.ported-scene-item-set-visible (#5733). signal_parent() is the
 * reference-only copy of the two-line helper (as the locked setter's);
 * source_has_audio() forwards to the live adapter
 * obs-scene-item-set-visible-fields.c.h in libobs.core-source, which calls the
 * helper itself. */
bool obs_sceneitem_set_visible_source_has_audio(obs_source_t *source);

static void signal_parent(obs_scene_t *parent, const char *command, calldata_t *params)
{
	calldata_set_ptr(params, "scene", parent);
	signal_handler_signal(parent->source->context.signals, command, params);
}

static inline bool source_has_audio(obs_source_t *source)
{
	return obs_sceneitem_set_visible_source_has_audio(source);
}
