/* The production adapter of the Rust owner of an encoder's frame rate override
 * (libobs/obs-encoder-fps-override-fields.c.h, #7706), compiled here once for every
 * test binary, over per-thread stand-ins for the video output calls, and a test
 * encoder that C fills and reads. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include "encoder_fps_override.h"

static _Thread_local oracle_fps_override_create create_call;
static _Thread_local oracle_fps_override_free free_call;

void oracle_encoder_fps_override_set_calls(oracle_fps_override_create create, oracle_fps_override_free free_video)
{
	create_call = create;
	free_call = free_video;
}

static video_t *fps_override_create(video_t *video, uint32_t divisor)
{
	return create_call ? create_call(video, divisor) : video_output_create_with_frame_rate_divisor(video, divisor);
}

static void fps_override_free(video_t *video)
{
	if (free_call)
		free_call(video);
	else
		video_output_free_frame_rate_divisor(video);
}

#define video_output_create_with_frame_rate_divisor fps_override_create
#define video_output_free_frame_rate_divisor fps_override_free
#include "encoder_fps_override_fields.inc"
#undef video_output_free_frame_rate_divisor
#undef video_output_create_with_frame_rate_divisor

/* A test encoder, and a log of the calls: a create is its divisor, a free is
 * minus the number of the output that it freed. Output n is &outputs[n]. */
#define FPS_LOG 16
static _Thread_local char outputs[8];
static _Thread_local int next_output;
static _Thread_local int64_t fps_log[FPS_LOG];
static _Thread_local size_t fps_log_len;

struct obs_encoder *oracle_encoder_fps_override_new(void);
void oracle_encoder_fps_override_delete(struct obs_encoder *encoder);
int oracle_encoder_fps_override_number(const video_t *video);
int oracle_encoder_fps_override_stored(const struct obs_encoder *encoder);
size_t oracle_encoder_fps_override_log(int64_t *log);

int oracle_encoder_fps_override_number(const video_t *video)
{
	for (int i = 1; i < 8; i++)
		if ((const char *)video == &outputs[i])
			return i;
	return video ? -1 : 0;
}

static void log_call(int64_t value)
{
	if (fps_log_len == FPS_LOG)
		abort();
	fps_log[fps_log_len++] = value;
}

static video_t *test_create(video_t *video, uint32_t divisor)
{
	log_call(divisor);
	if (!video || divisor < 2)
		return NULL;
	return (video_t *)&outputs[++next_output];
}

static void test_free(video_t *video)
{
	log_call(-oracle_encoder_fps_override_number(video));
}

struct obs_encoder *oracle_encoder_fps_override_new(void)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	if (!encoder)
		abort();
	next_output = 0;
	fps_log_len = 0;
	oracle_encoder_fps_override_set_calls(test_create, test_free);
	return encoder;
}

void oracle_encoder_fps_override_delete(struct obs_encoder *encoder)
{
	oracle_encoder_fps_override_set_calls(NULL, NULL);
	free(encoder);
}

/* The number of the output in the encoder's field, 0 for NULL. */
int oracle_encoder_fps_override_stored(const struct obs_encoder *encoder)
{
	return oracle_encoder_fps_override_number(encoder->fps_override);
}

/* Copies the log, FPS_LOG entries at most; returns its length. */
size_t oracle_encoder_fps_override_log(int64_t *log)
{
	memcpy(log, fps_log, fps_log_len * sizeof(*log));
	return fps_log_len;
}
