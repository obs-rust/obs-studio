/* The mutex recorder an oracle puts behind the Rust owner of an encoder's
 * callback list (encoder_callbacks.c), for the calling thread; without one it
 * is the real mutex. Whoever installs it takes it away again with NULL. */
#pragma once

#include "libobs/build/libobs.pch.h"

struct oracle_encoder_callbacks_hooks {
	int (*lock)(pthread_mutex_t *mutex);
	int (*unlock)(pthread_mutex_t *mutex);
};

void oracle_encoder_callbacks_set(const struct oracle_encoder_callbacks_hooks *hooks);
