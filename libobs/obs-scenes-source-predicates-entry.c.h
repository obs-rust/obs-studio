#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_transition_active_run() and
 * obs_scene_source_has_audio_run(), which the static scene_transition_active()
 * and source_has_audio() of obs-scenes-source-predicates-fields.c.h call: the
 * original statics of obs-scenes-source-predicates.c.h, later in this group
 * (#7326). The hybrid's are the Rust ones. */
bool obs_scene_transition_active_run(obs_source_t *transition);
bool obs_scene_source_has_audio_run(obs_source_t *source);

static inline bool scene_transition_active(obs_source_t *transition);
static inline bool source_has_audio(obs_source_t *source);

bool obs_scene_transition_active_run(obs_source_t *transition)
{
	return scene_transition_active(transition);
}

bool obs_scene_source_has_audio_run(obs_source_t *source)
{
	return source_has_audio(source);
}
