/* Lets a parity oracle see the mutex calls of the Rust guard of an encoder's
 * init_mutex (encoder_init_lock.c, #7706). */
#pragma once
#include "libobs/build/libobs.pch.h"

struct oracle_encoder_init_lock_hooks {
	int (*lock)(pthread_mutex_t *mutex);
	int (*unlock)(pthread_mutex_t *mutex);
	int (*trylock)(pthread_mutex_t *mutex);
};

/* For this thread, until it is set to NULL. A NULL member is the real call. */
void oracle_encoder_init_lock_set(const struct oracle_encoder_init_lock_hooks *hooks);
