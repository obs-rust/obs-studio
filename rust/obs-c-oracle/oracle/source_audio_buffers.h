/* The recorder an oracle puts behind the lock of the Rust owner of a source's
 * audio input buffers (source_audio_buffers.c), for the calling thread.
 * Whoever installs one takes it away again with NULL. */
#pragma once

#include "libobs/build/libobs.pch.h"

struct oracle_audio_buffers_hooks {
	int (*lock)(pthread_mutex_t *mutex);
	int (*unlock)(pthread_mutex_t *mutex);
};

void oracle_audio_buffers_set_hooks(const struct oracle_audio_buffers_hooks *hooks);
