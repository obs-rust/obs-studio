#include "libobs/build/libobs.pch.h"

/* scene_transition_active() and source_has_audio(), moved verbatim out of
 * obs-scene.c.h (#7326): whether a show or hide transition is running (its
 * audio or video side), and whether a source's flags say it has audio. Every
 * caller reaches them through declarations in this unity group. */

static inline bool scene_transition_active(obs_source_t *transition)
{
	return transition && (os_atomic_load_bool(&transition->transitioning_audio) ||
			      os_atomic_load_bool(&transition->transitioning_video));
}

static inline bool source_has_audio(obs_source_t *source)
{
	return (source->info.output_flags & (OBS_SOURCE_AUDIO | OBS_SOURCE_COMPOSITE)) != 0;
}
