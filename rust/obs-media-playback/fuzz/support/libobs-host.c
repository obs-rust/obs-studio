/* The few libobs calls shared/media-playback makes, for the media_open fuzz
 * target (#7691). The target fuzzes media-playback and its Rust port, not
 * libobs, so it links no libobs: the event, semaphore, thread name and frame
 * layout code is libobs's own C, included here; memory, logging, the clock
 * and the frame interval are small stand-ins. */

/* First: its precompiled header asks for _GNU_SOURCE (pthread_setname_np). */
#include "util/threading-posix.c.h"
#include "media-io/video-frame.c.h"
#include "media-io/video-matrices.c.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

/* libobs aligns every allocation to 32 bytes (bmem.c.h). */
void *bmalloc(size_t size)
{
	void *ptr = NULL;
	if (posix_memalign(&ptr, 32, size ? size : 1) != 0)
		abort();
	return ptr;
}

void *brealloc(void *ptr, size_t size)
{
	void *out = realloc(ptr, size ? size : 1);
	if (!out)
		abort();
	return out;
}

void bfree(void *ptr)
{
	free(ptr);
}

void *bmemdup(const void *ptr, size_t size)
{
	void *out = bmalloc(size);
	if (size)
		memcpy(out, ptr, size);
	return out;
}

int base_get_alignment(void)
{
	return 32;
}

/* Formats every message, so a wrong format argument shows under ASan, and
 * drops it: the fuzzer's output stays readable. */
void blogva(int log_level, const char *format, va_list args)
{
	char out[4096];
	(void)log_level;
	vsnprintf(out, sizeof(out), format, args);
}

void blog(int log_level, const char *format, ...)
{
	va_list args;
	va_start(args, format);
	blogva(log_level, format, args);
	va_end(args);
}

uint64_t os_gettime_ns(void)
{
	struct timespec ts;
	clock_gettime(CLOCK_MONOTONIC, &ts);
	return (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec;
}

/* libobs's vec3_rotate() (graphics/vec3.c.h, whose other functions need
 * more of libobs), for the colour matrices. */
void vec3_rotate(struct vec3 *dst, const struct vec3 *v, const struct matrix3 *m)
{
	struct vec3 temp;
	struct matrix3 src;

	vec3_copy(&temp, v);
	matrix3_copy(&src, m);

	dst->x = vec3_dot(&temp, &src.x);
	dst->y = vec3_dot(&temp, &src.y);
	dst->z = vec3_dot(&temp, &src.z);
	dst->w = 0.0f;
}

/* A 30 fps canvas. */
uint64_t obs_get_frame_interval_ns(void)
{
	return 1000000000ULL / 30;
}

/* libobs's obs_source_frame_init() without the NULL log. */
void obs_source_frame_init(struct obs_source_frame *frame, enum video_format format, uint32_t width, uint32_t height)
{
	struct video_frame vid_frame;

	video_frame_init(&vid_frame, format, width, height);
	frame->format = format;
	frame->width = width;
	frame->height = height;

	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		frame->data[i] = vid_frame.data[i];
		frame->linesize[i] = vid_frame.linesize[i];
	}
}

/* The fields and planes libobs's obs_source_frame_copy() copies. */
void obs_source_frame_copy(struct obs_source_frame *dst, const struct obs_source_frame *src)
{
	dst->flip = src->flip;
	dst->flags = src->flags;
	dst->trc = src->trc;
	dst->full_range = src->full_range;
	dst->max_luminance = src->max_luminance;
	dst->timestamp = src->timestamp;
	memcpy(dst->color_matrix, src->color_matrix, sizeof(float) * 16);
	if (!dst->full_range) {
		memcpy(dst->color_range_min, src->color_range_min, sizeof(float) * 3);
		memcpy(dst->color_range_max, src->color_range_max, sizeof(float) * 3);
	}
	video_frame_copy((struct video_frame *)dst, (const struct video_frame *)src, src->format, dst->height);
}
