#include "libobs/build/libobs.pch.h"

/* The encoder and output steps of full_stop() (#6293). The Rust core runs
 * them in the original's order; C keeps gpu_encode_available(), the failure
 * flag, the interleaved mutex, the output calls and remove_connection(). The
 * output list and the callback list have their own owners
 * (obs-encoder-outputs-fields.c.h and obs-encoder-callbacks-fields.c.h, #7706).
 * Hidden in libobs: not EXPORT.
 * gpu_encode_available() stays in
 * obs-encoder.c.h and remove_connection() is hidden Rust
 * (obs-output::encoder_remove_connection, #6296); the two entries for them
 * also serve obs-encoder-full-stop-support.c.h, which lets the original run in
 * the C reference's isolated group. */
static inline bool gpu_encode_available(const struct obs_encoder *encoder);
void remove_connection(struct obs_encoder *encoder, bool shutdown);

bool obs_encoder_full_stop_entry_gpu_encode(const obs_encoder_t *encoder);
void obs_encoder_full_stop_entry_set_gpu_failed(obs_encoder_t *encoder);
bool obs_encoder_full_stop_entry_output_active(const obs_output_t *output);
void obs_encoder_full_stop_entry_force_stop(obs_output_t *output);
void obs_encoder_full_stop_entry_lock_interleaved(obs_output_t *output);
void obs_encoder_full_stop_entry_send_null_packet(obs_output_t *output);
void obs_encoder_full_stop_entry_unlock_interleaved(obs_output_t *output);
void obs_encoder_full_stop_entry_remove_connection(obs_encoder_t *encoder, bool shutdown);

bool obs_encoder_full_stop_entry_gpu_encode(const obs_encoder_t *encoder)
{
	return gpu_encode_available(encoder);
}

void obs_encoder_full_stop_entry_set_gpu_failed(obs_encoder_t *encoder)
{
	os_atomic_set_bool(&encoder->gpu_encode_failed, true);
}

bool obs_encoder_full_stop_entry_output_active(const obs_output_t *output)
{
	return obs_output_active(output);
}

void obs_encoder_full_stop_entry_force_stop(obs_output_t *output)
{
	obs_output_force_stop(output);
}

void obs_encoder_full_stop_entry_lock_interleaved(obs_output_t *output)
{
	pthread_mutex_lock(&output->interleaved_mutex);
}

void obs_encoder_full_stop_entry_send_null_packet(obs_output_t *output)
{
	output->info.encoded_packet(output->context.data, NULL);
}

void obs_encoder_full_stop_entry_unlock_interleaved(obs_output_t *output)
{
	pthread_mutex_unlock(&output->interleaved_mutex);
}

void obs_encoder_full_stop_entry_remove_connection(obs_encoder_t *encoder, bool shutdown)
{
	remove_connection(encoder, shutdown);
}
