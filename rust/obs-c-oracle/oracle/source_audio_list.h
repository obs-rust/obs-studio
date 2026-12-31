/* The core and the mutex recorder an oracle puts behind the Rust owner of the
 * audio source list (source_audio_list.c), for the calling thread; without a
 * recorder it is the real mutex. Whoever installs them takes them away again
 * with NULL. */
#pragma once

#include "libobs/build/libobs.pch.h"

struct oracle_audio_list_hooks {
	int (*lock)(pthread_mutex_t *mutex);
	int (*unlock)(pthread_mutex_t *mutex);
};

void oracle_audio_list_set(struct obs_core *core, const struct oracle_audio_list_hooks *hooks);
