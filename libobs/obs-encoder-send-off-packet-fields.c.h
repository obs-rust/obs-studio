#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust send_off_encoder_packet() (#6687), the
 * hand-off of one encoded packet that do_encode() (obs-encoder-do-encode.c.h) and the
 * GPU encode thread (obs-video-gpu-encode.c.h) call after each encode: the
 * error log and full_stop(), the encoder's first_received, offset_usec and
 * start_ts, the packet's dts, timebase_den, pts, type, dts_usec and
 * sys_dts_usec, pause.mutex and pause.ts_offset, the encoder_packet_times
 * array (read, and the copy and erase of the entry Rust picks), the debug
 * log, callbacks_mutex, the callback count, obs_encoder_send_packet() for
 * one callback, and the frame count. Rust decides which are used, in which
 * order, and computes every timestamp. Hidden in libobs: not EXPORT. */

void full_stop(struct obs_encoder *encoder);
void send_off_encoder_packet(obs_encoder_t *encoder, bool success, bool received, struct encoder_packet *pkt);
void obs_encoder_send_packet(struct obs_encoder *encoder, struct encoder_callback *cb, struct encoder_packet *packet,
			     struct encoder_packet_time *packet_time);

void obs_encoder_send_off_log_error(const struct obs_encoder *encoder);
void obs_encoder_send_off_log_error(const struct obs_encoder *encoder)
{
	blog(LOG_ERROR, "Error encoding with encoder '%s'", encoder->context.name);
}

void obs_encoder_send_off_full_stop(struct obs_encoder *encoder);
void obs_encoder_send_off_full_stop(struct obs_encoder *encoder)
{
	full_stop(encoder);
}

bool obs_encoder_send_off_first_received(struct obs_encoder *encoder);
bool obs_encoder_send_off_first_received(struct obs_encoder *encoder)
{
	return os_atomic_load_bool(&encoder->first_received);
}

void obs_encoder_send_off_set_first_received(struct obs_encoder *encoder);
void obs_encoder_send_off_set_first_received(struct obs_encoder *encoder)
{
	os_atomic_set_bool(&encoder->first_received, true);
}

int64_t obs_encoder_send_off_offset_usec(const struct obs_encoder *encoder);
int64_t obs_encoder_send_off_offset_usec(const struct obs_encoder *encoder)
{
	return encoder->offset_usec;
}

void obs_encoder_send_off_set_offset_usec(struct obs_encoder *encoder, int64_t offset_usec);
void obs_encoder_send_off_set_offset_usec(struct obs_encoder *encoder, int64_t offset_usec)
{
	encoder->offset_usec = offset_usec;
}

uint64_t obs_encoder_send_off_start_ts(const struct obs_encoder *encoder);
uint64_t obs_encoder_send_off_start_ts(const struct obs_encoder *encoder)
{
	return encoder->start_ts;
}

void obs_encoder_send_off_lock_pause(struct obs_encoder *encoder);
void obs_encoder_send_off_lock_pause(struct obs_encoder *encoder)
{
	pthread_mutex_lock(&encoder->pause.mutex);
}

uint64_t obs_encoder_send_off_pause_ts_offset(const struct obs_encoder *encoder);
uint64_t obs_encoder_send_off_pause_ts_offset(const struct obs_encoder *encoder)
{
	return encoder->pause.ts_offset;
}

void obs_encoder_send_off_unlock_pause(struct obs_encoder *encoder);
void obs_encoder_send_off_unlock_pause(struct obs_encoder *encoder)
{
	pthread_mutex_unlock(&encoder->pause.mutex);
}

/* The array and its count, read only; *num is 0 when the array is NULL. */
const struct encoder_packet_time *obs_encoder_send_off_times(const struct obs_encoder *encoder, size_t *num);
const struct encoder_packet_time *obs_encoder_send_off_times(const struct obs_encoder *encoder, size_t *num)
{
	*num = encoder->encoder_packet_times.array ? encoder->encoder_packet_times.num : 0;
	return encoder->encoder_packet_times.array;
}

/* Copies entry idx (< num) to *out and erases it from the array. */
void obs_encoder_send_off_take_time(struct obs_encoder *encoder, size_t idx, struct encoder_packet_time *out);
void obs_encoder_send_off_take_time(struct obs_encoder *encoder, size_t idx, struct encoder_packet_time *out)
{
	*out = encoder->encoder_packet_times.array[idx];
	da_erase(encoder->encoder_packet_times, idx);
}

void obs_encoder_send_off_log_no_time(int64_t pts);
void obs_encoder_send_off_log_no_time(int64_t pts)
{
	blog(LOG_DEBUG, "%s: Encoder packet timing for PTS %" PRId64 " not found", "send_off_encoder_packet", pts);
}

void obs_encoder_send_off_lock_callbacks(struct obs_encoder *encoder);
void obs_encoder_send_off_lock_callbacks(struct obs_encoder *encoder)
{
	pthread_mutex_lock(&encoder->callbacks_mutex);
}

size_t obs_encoder_send_off_callback_count(const struct obs_encoder *encoder);
size_t obs_encoder_send_off_callback_count(const struct obs_encoder *encoder)
{
	return encoder->callbacks.num;
}

/* obs_encoder_send_packet() for callback idx (< the count), under
 * callbacks_mutex. */
void obs_encoder_send_off_send(struct obs_encoder *encoder, size_t idx, struct encoder_packet *pkt,
			       struct encoder_packet_time *packet_time);
void obs_encoder_send_off_send(struct obs_encoder *encoder, size_t idx, struct encoder_packet *pkt,
			       struct encoder_packet_time *packet_time)
{
	obs_encoder_send_packet(encoder, encoder->callbacks.array + idx, pkt, packet_time);
}

void obs_encoder_send_off_unlock_callbacks(struct obs_encoder *encoder);
void obs_encoder_send_off_unlock_callbacks(struct obs_encoder *encoder)
{
	pthread_mutex_unlock(&encoder->callbacks_mutex);
}

void obs_encoder_send_off_count_frame(struct obs_encoder *encoder);
void obs_encoder_send_off_count_frame(struct obs_encoder *encoder)
{
	encoder->encoded_frames++;
}
