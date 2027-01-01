/* The production adapter of the Rust owner of an encoder's pairing and start
 * times (libobs/obs-encoder-timing-fields.c.h, #7706), compiled here once for
 * every test binary, and a test encoder that C fills and reads. */
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

struct obs_encoder *oracle_encoder_timing_new(void);
void oracle_encoder_timing_delete(struct obs_encoder *encoder);
void oracle_encoder_timing_values(struct obs_encoder *encoder, uint64_t *values, bool write);
void oracle_encoder_timing_push(struct obs_encoder *encoder, obs_weak_encoder_t *weak);
size_t oracle_encoder_timing_num(const struct obs_encoder *encoder);
bool oracle_encoder_timing_has_array(const struct obs_encoder *encoder);
obs_weak_encoder_t *oracle_encoder_timing_at(const struct obs_encoder *encoder, size_t idx);

struct obs_encoder *oracle_encoder_timing_new(void)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	if (!encoder)
		abort();
	return encoder;
}

void oracle_encoder_timing_delete(struct obs_encoder *encoder)
{
	da_free(encoder->paired_encoders);
	free(encoder);
}

/* first_received, first_raw_ts, start_ts_set, start_ts; `write` stores the
 * values, otherwise they are read. */
void oracle_encoder_timing_values(struct obs_encoder *encoder, uint64_t *values, bool write)
{
	if (write) {
		encoder->first_received = values[0] != 0;
		encoder->first_raw_ts = values[1];
		encoder->start_ts_set = values[2] != 0;
		encoder->start_ts = values[3];
	} else {
		values[0] = encoder->first_received;
		values[1] = encoder->first_raw_ts;
		values[2] = encoder->start_ts_set;
		values[3] = encoder->start_ts;
	}
}

void oracle_encoder_timing_push(struct obs_encoder *encoder, obs_weak_encoder_t *weak)
{
	da_push_back(encoder->paired_encoders, &weak);
}

size_t oracle_encoder_timing_num(const struct obs_encoder *encoder)
{
	return encoder->paired_encoders.num;
}

bool oracle_encoder_timing_has_array(const struct obs_encoder *encoder)
{
	return encoder->paired_encoders.array != NULL;
}

obs_weak_encoder_t *oracle_encoder_timing_at(const struct obs_encoder *encoder, size_t idx)
{
	return encoder->paired_encoders.array[idx];
}

#include "encoder_timing_fields.inc"
