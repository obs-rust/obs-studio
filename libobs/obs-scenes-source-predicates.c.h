#include "libobs/build/libobs.pch.h"

/* scene_transition_active() and source_has_audio(), moved verbatim out of
 * obs-scene.c.h (#7326), kept for the C reference (group
 * libobs.ported-scenes-source-predicates), where
 * obs-scenes-source-predicates-entry.c.h gives them the
 * obs_scene_transition_active_run() and obs_scene_source_has_audio_run()
 * symbols. The hybrid runs the Rust port (obs-scene::source_predicates) over
 * obs-scenes-source-predicates-fields.c.h, whose static wrappers keep the
 * names for obs-scene.c.h and the adapters of the core-source group. */

static inline bool scene_transition_active(obs_source_t *transition)
{
	return transition && (os_atomic_load_bool(&transition->transitioning_audio) ||
			      os_atomic_load_bool(&transition->transitioning_video));
}

static inline bool source_has_audio(obs_source_t *source)
{
	return (source->info.output_flags & (OBS_SOURCE_AUDIO | OBS_SOURCE_COMPOSITE)) != 0;
}
