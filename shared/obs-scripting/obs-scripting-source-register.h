#pragma once

/* A script's obs_register_source(), told whether libobs kept the type
 * (obs-rust/obs-studio#6507).
 *
 * obs_register_source() returns nothing. When it refuses a type (an id a
 * plugin already registered, COMPOSITE with AUDIO or ASYNC, a missing
 * callback, ...) it has already passed info->type_data to
 * info->free_type_data. A script binding that then links its definition
 * into a list would link freed memory.
 *
 * So the binding's free_type_data asks obs_scripting_source_free_deferred()
 * first, with the definition's mutex held. During the registration it
 * answers true: the free is skipped and the registration is marked refused.
 * obs_scripting_register_source() then returns false, and the caller, which
 * still owns the definition, frees it. After the registration, every free
 * goes ahead. */

#include <obs.h>
#include <util/threading.h>

#include <stdbool.h>

struct obs_scripting_source_registration {
	bool registering;
	bool refused;
};

static inline bool obs_scripting_source_free_deferred(struct obs_scripting_source_registration *reg)
{
	if (!reg->registering)
		return false;
	reg->refused = true;
	return true;
}

static inline bool obs_scripting_register_source(struct obs_source_info *info, pthread_mutex_t *mutex,
						 struct obs_scripting_source_registration *reg)
{
	pthread_mutex_lock(mutex);
	reg->registering = true;
	reg->refused = false;
	pthread_mutex_unlock(mutex);

	obs_register_source(info);

	pthread_mutex_lock(mutex);
	reg->registering = false;
	bool kept = !reg->refused;
	pthread_mutex_unlock(mutex);
	return kept;
}
