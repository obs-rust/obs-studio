/* The recorder an oracle puts behind the Rust owner of the async frames
 * (source_async_frames.c), for the calling thread. A NULL member is the real
 * call. Whoever installs one takes it away again with NULL. */
#pragma once

#include "libobs/build/libobs.pch.h"

struct oracle_async_frames_hooks {
	int (*lock)(pthread_mutex_t *mutex);
	int (*unlock)(pthread_mutex_t *mutex);
	struct obs_source_frame *(*create)(enum video_format format, uint32_t width, uint32_t height);
	void (*destroy)(struct obs_source_frame *frame);
	void (*copy)(struct obs_source_frame *dst, const struct obs_source_frame *src);
	void (*free_array)(struct darray *array);
};

void oracle_async_frames_set_hooks(const struct oracle_async_frames_hooks *hooks);
