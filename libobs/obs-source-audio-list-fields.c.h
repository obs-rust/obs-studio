#include "libobs/build/libobs.pch.h"

/* What the Rust owner of the core's audio source list (obs-core,
 * ffi/source_audio_list.rs, #7708) needs from C: the list's head, where a
 * source's links are, and audio_sources_mutex. The links stay in the C
 * structs, because the unchanged C tests read them there;
 * ci/test_audio_source_list_access.py lists who else may.
 *
 * The mutex is locked here, not from Rust: on Windows, C and Rust can link
 * two pthread libraries with different mutex types. */

const struct obs_source_audio_list_offsets obs_source_audio_list_offsets = {
	.next = offsetof(struct obs_source, next_audio_source),
	.prev_next = offsetof(struct obs_source, prev_next_audio_source),
};

struct obs_source **obs_source_audio_list_head(void)
{
	return &obs->data.first_audio_source;
}

void obs_source_audio_list_lock(void)
{
	pthread_mutex_lock(&obs->data.audio_sources_mutex);
}

void obs_source_audio_list_unlock(void)
{
	pthread_mutex_unlock(&obs->data.audio_sources_mutex);
}
