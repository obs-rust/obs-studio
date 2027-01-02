/* Lets a parity oracle see the mutex calls of the Rust owner of an encoder's
 * regions of interest (encoder_regions.c, #7706). */
#pragma once
#include "libobs/build/libobs.pch.h"

struct oracle_encoder_regions_hooks {
	int (*lock)(pthread_mutex_t *mutex);
	int (*unlock)(pthread_mutex_t *mutex);
};

/* For this thread, until it is set to NULL. */
void oracle_encoder_regions_set(const struct oracle_encoder_regions_hooks *hooks);
