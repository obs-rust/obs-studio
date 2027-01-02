/* The production adapter of the Rust owner of an encoder's audio buffers and pts
 * (libobs/obs-encoder-frames-fields.c.h, #7706), compiled here once for every
 * test binary, and a test encoder that C fills and reads. */
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

struct obs_encoder *oracle_encoder_frames_new(size_t frame_bytes);
void oracle_encoder_frames_delete(struct obs_encoder *encoder);
int64_t oracle_encoder_frames_pts(struct obs_encoder *encoder, const int64_t *store);
void oracle_encoder_frames_push(struct obs_encoder *encoder, size_t plane, const uint8_t *data, size_t size);
size_t oracle_encoder_frames_peek(struct obs_encoder *encoder, size_t plane, uint8_t *data, size_t size);
const uint8_t *oracle_encoder_frames_output(const struct obs_encoder *encoder, size_t plane);
int64_t oracle_encoder_frames_offset(struct obs_encoder *encoder, const int64_t *store);
void oracle_encoder_frames_push_time(struct obs_encoder *encoder, const struct encoder_packet_time *time);
size_t oracle_encoder_frames_times(const struct obs_encoder *encoder, struct encoder_packet_time *times, size_t max);
void oracle_encoder_frames_time_layout(size_t *layout);

/* An encoder whose output planes hold frame_bytes bytes each. */
struct obs_encoder *oracle_encoder_frames_new(size_t frame_bytes)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	if (!encoder)
		abort();
	for (size_t i = 0; i < MAX_AV_PLANES; i++)
		encoder->audio_output_buffer[i] = bzalloc(frame_bytes);
	return encoder;
}

void oracle_encoder_frames_delete(struct obs_encoder *encoder)
{
	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		deque_free(&encoder->audio_input_buffer[i]);
		bfree(encoder->audio_output_buffer[i]);
	}
	da_free(encoder->encoder_packet_times);
	free(encoder);
}

/* cur_pts, after storing *store when it is not NULL. */
int64_t oracle_encoder_frames_pts(struct obs_encoder *encoder, const int64_t *store)
{
	if (store)
		encoder->cur_pts = *store;
	return encoder->cur_pts;
}

void oracle_encoder_frames_push(struct obs_encoder *encoder, size_t plane, const uint8_t *data, size_t size)
{
	deque_push_back(&encoder->audio_input_buffer[plane], data, size);
}

/* How many bytes the plane's deque holds; the first ones go to data. */
size_t oracle_encoder_frames_peek(struct obs_encoder *encoder, size_t plane, uint8_t *data, size_t size)
{
	struct deque *dq = &encoder->audio_input_buffer[plane];
	if (dq->size)
		deque_peek_front(dq, data, dq->size < size ? dq->size : size);
	return dq->size;
}

const uint8_t *oracle_encoder_frames_output(const struct obs_encoder *encoder, size_t plane)
{
	return encoder->audio_output_buffer[plane];
}

/* offset_usec, after storing *store when it is not NULL. */
int64_t oracle_encoder_frames_offset(struct obs_encoder *encoder, const int64_t *store)
{
	if (store)
		encoder->offset_usec = *store;
	return encoder->offset_usec;
}

void oracle_encoder_frames_push_time(struct obs_encoder *encoder, const struct encoder_packet_time *time)
{
	da_push_back(encoder->encoder_packet_times, time);
}

/* Copies the first `max` packet times; returns how many there are. */
size_t oracle_encoder_frames_times(const struct obs_encoder *encoder, struct encoder_packet_time *times, size_t max)
{
	for (size_t i = 0; i < encoder->encoder_packet_times.num && i < max; i++)
		times[i] = encoder->encoder_packet_times.array[i];
	return encoder->encoder_packet_times.num;
}

/* The size of struct encoder_packet_time and the offset of each field. */
void oracle_encoder_frames_time_layout(size_t *layout)
{
	layout[0] = sizeof(struct encoder_packet_time);
	layout[1] = offsetof(struct encoder_packet_time, pts);
	layout[2] = offsetof(struct encoder_packet_time, cts);
	layout[3] = offsetof(struct encoder_packet_time, fer);
	layout[4] = offsetof(struct encoder_packet_time, ferc);
	layout[5] = offsetof(struct encoder_packet_time, pir);
}

#include "encoder_frames_fields.inc"
