#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_get_transition_by_uuid() shim (#5659):
 * source lookup, transition-type check and source release stay behind one-call
 * adapters so Rust reads no private struct obs_source layout and tests/oracles
 * can trace every call without colliding with the real exports of
 * obs_get_source_by_uuid() and obs_source_release(). */

obs_source_t *obs_get_transition_by_uuid_source(const char *uuid);
obs_source_t *obs_get_transition_by_uuid_source(const char *uuid)
{
	return obs_get_source_by_uuid(uuid);
}

bool obs_get_transition_by_uuid_is_transition(const obs_source_t *source);
bool obs_get_transition_by_uuid_is_transition(const obs_source_t *source)
{
	return source->info.type == OBS_SOURCE_TYPE_TRANSITION;
}

void obs_get_transition_by_uuid_release_source(obs_source_t *source);
void obs_get_transition_by_uuid_release_source(obs_source_t *source)
{
	obs_source_release(source);
}
