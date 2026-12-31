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

/* Another fixture's groups, which are not struct obs_encoder_group: its lock,
 * where its started count is, and its unlock, each called with the group. For
 * the calling thread, until NULL or a new test group (encoder_group.c); the
 * hooks above go first. */
typedef void (*oracle_foreign_group_fn)(void *group);
typedef uint32_t *(*oracle_foreign_started_fn)(void *group);
void oracle_encoder_group_foreign(oracle_foreign_group_fn lock, oracle_foreign_started_fn started,
				  oracle_foreign_group_fn unlock);
