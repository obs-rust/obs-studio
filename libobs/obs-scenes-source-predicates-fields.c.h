#include "libobs/build/libobs.pch.h"

/* The reads of scene_transition_active() and source_has_audio() (#7326),
 * which the Rust obs_scene_transition_active_run() and
 * obs_scene_source_has_audio_run() decide over; C keeps the transition's
 * transitioning_audio and transitioning_video atomics and the source's
 * output flags, so no layout is mirrored. Hidden in libobs: not EXPORT.
 *
 * The statics stay here for obs-scene.c.h and the adapters of this unity
 * group that declare them. The C reference's
 * obs-scenes-source-predicates-entry.c.h gives the originals the same
 * symbols. */
bool obs_scene_transition_active_run(obs_source_t *transition);
bool obs_scene_source_has_audio_run(obs_source_t *source);

bool obs_scene_source_predicates_transitioning_audio(obs_source_t *transition);
bool obs_scene_source_predicates_transitioning_video(obs_source_t *transition);
uint32_t obs_scene_source_predicates_output_flags(obs_source_t *source);

static inline bool scene_transition_active(obs_source_t *transition)
{
	return obs_scene_transition_active_run(transition);
}

static inline bool source_has_audio(obs_source_t *source)
{
	return obs_scene_source_has_audio_run(source);
}

bool obs_scene_source_predicates_transitioning_audio(obs_source_t *transition)
{
	return os_atomic_load_bool(&transition->transitioning_audio);
}

bool obs_scene_source_predicates_transitioning_video(obs_source_t *transition)
{
	return os_atomic_load_bool(&transition->transitioning_video);
}

uint32_t obs_scene_source_predicates_output_flags(obs_source_t *source)
{
	return source->info.output_flags;
}
