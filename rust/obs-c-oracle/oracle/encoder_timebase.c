/* The production adapter of the Rust owner of an encoder's timebase and frame rate
 * divisor (libobs/obs-encoder-timebase-fields.c.h, #7706), compiled here once for
 * every test binary, and a test encoder that C fills and reads. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include "encoder_timebase.h"

struct obs_encoder *oracle_encoder_timebase_new(const uint32_t *values);
void oracle_encoder_timebase_read(const struct obs_encoder *encoder, uint32_t *values);
void oracle_encoder_timebase_delete(struct obs_encoder *encoder);

/* The three values are timebase_num, timebase_den and frame_rate_divisor. */
struct obs_encoder *oracle_encoder_timebase_new(const uint32_t *values)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	if (!encoder)
		abort();
	encoder->timebase_num = values[0];
	encoder->timebase_den = values[1];
	encoder->frame_rate_divisor = values[2];
	return encoder;
}

void oracle_encoder_timebase_read(const struct obs_encoder *encoder, uint32_t *values)
{
	values[0] = encoder->timebase_num;
	values[1] = encoder->timebase_den;
	values[2] = encoder->frame_rate_divisor;
}

void oracle_encoder_timebase_delete(struct obs_encoder *encoder)
{
	free(encoder);
}

static _Thread_local oracle_encoder_timebase_hook timebase_hook;

void oracle_encoder_timebase_set_hook(oracle_encoder_timebase_hook hook)
{
	timebase_hook = hook;
}

/* The adapter, renamed so that the hook comes first. */
#define obs_encoder_timebase_of timebase_adapter
struct obs_encoder_timebase obs_encoder_timebase_of(obs_encoder_t *encoder);
#include "encoder_timebase_fields.inc"
#undef obs_encoder_timebase_of

struct obs_encoder_timebase obs_encoder_timebase_of(obs_encoder_t *encoder)
{
	struct obs_encoder_timebase timebase = {0};
	if (timebase_hook && timebase_hook(encoder, &timebase))
		return timebase;
	return timebase_adapter(encoder);
}
