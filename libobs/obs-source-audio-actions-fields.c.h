#include "libobs/build/libobs.pch.h"

/* What the Rust owner of a source's queue of audio actions (obs-core,
 * ffi/source_audio_actions.rs, #7708) needs from C: where the queue is, and
 * audio_actions_mutex. The queue stays in struct obs_source, because the
 * unchanged C tests read and write it there;
 * ci/test_audio_actions_field_access.py lists who else may.
 *
 * The mutex is locked here, not from Rust: on Windows, C and Rust can link
 * two pthread libraries with different mutex types. */

/* The owner mirrors struct audio_action and its types. */
_Static_assert(AUDIO_ACTION_VOL == 0, "AUDIO_ACTION_VOL");
_Static_assert(AUDIO_ACTION_MUTE == 1, "AUDIO_ACTION_MUTE");
_Static_assert(AUDIO_ACTION_PTT == 2, "AUDIO_ACTION_PTT");
_Static_assert(AUDIO_ACTION_PTM == 3, "AUDIO_ACTION_PTM");
_Static_assert(sizeof(enum audio_action_type) == sizeof(int), "enum audio_action_type is an int");
_Static_assert(sizeof(struct audio_action) == 16, "struct audio_action");
_Static_assert(offsetof(struct audio_action, type) == 8, "audio_action.type");
_Static_assert(offsetof(struct audio_action, vol) == 12, "audio_action.vol");
_Static_assert(offsetof(struct audio_action, set) == 12, "audio_action.set");

struct darray *obs_source_audio_actions_queue(obs_source_t *source)
{
	return &source->audio_actions.da;
}

void obs_source_audio_actions_lock(obs_source_t *source)
{
	pthread_mutex_lock(&source->audio_actions_mutex);
}

void obs_source_audio_actions_unlock(obs_source_t *source)
{
	pthread_mutex_unlock(&source->audio_actions_mutex);
}
