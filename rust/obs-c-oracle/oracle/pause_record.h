/* Lets a parity oracle see the mutex calls of the Rust owner of a pause record
 * (pause_record.c, #7706). */
#pragma once
#include "libobs/build/libobs.pch.h"

struct oracle_pause_record_hooks {
	int (*lock)(pthread_mutex_t *mutex);
	int (*unlock)(pthread_mutex_t *mutex);
};

/* For this thread, until it is set to NULL. */
void oracle_pause_record_set(const struct oracle_pause_record_hooks *hooks);
