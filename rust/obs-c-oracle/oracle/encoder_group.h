/* The mutex recorder an oracle puts behind the Rust owner of an encoder group's
 * members (encoder_group.c), for the calling thread; without one it is the real
 * mutex. Whoever installs it takes it away again with NULL. */
#pragma once

#include "libobs/build/libobs.pch.h"

struct oracle_encoder_group_hooks {
	int (*lock)(pthread_mutex_t *mutex);
	int (*unlock)(pthread_mutex_t *mutex);
};

void oracle_encoder_group_set(const struct oracle_encoder_group_hooks *hooks);
