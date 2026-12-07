#include "libobs/build/libobs.pch.h"

/* The encoder and output steps of full_stop() (#6293). The Rust core runs
 * them in the original's order; C keeps gpu_encode_available(), the failure
 * flag, the outputs, callbacks and interleaved mutexes, the output list, the
 * output calls, the callbacks' free and remove_connection(), so no layout is
 * mirrored. Hidden in libobs: not EXPORT. gpu_encode_available() stays in
 * obs-encoder.c.h and remove_connection() is hidden Rust
 * (obs-output::encoder_remove_connection, #6296); the two entries for them
 * also serve obs-encoder-full-stop-support.c.h, which lets the original run in
 * the C reference's isolated group. */
static inline bool gpu_encode_available(const struct obs_encoder *encoder);
void remove_connection(struct obs_encoder *encoder, bool shutdown);

bool obs_encoder_full_stop_entry_gpu_encode(const obs_encoder_t *encoder);
void obs_encoder_full_stop_entry_set_gpu_failed(obs_encoder_t *encoder);
void obs_encoder_full_stop_entry_lock_outputs(obs_encoder_t *encoder);
void obs_encoder_full_stop_entry_unlock_outputs(obs_encoder_t *encoder);
size_t obs_encoder_full_stop_entry_output_count(const obs_encoder_t *encoder);
obs_output_t *obs_encoder_full_stop_entry_output(const obs_encoder_t *encoder, size_t idx);
bool obs_encoder_full_stop_entry_output_active(const obs_output_t *output);
void obs_encoder_full_stop_entry_force_stop(obs_output_t *output);
void obs_encoder_full_stop_entry_lock_interleaved(obs_output_t *output);
void obs_encoder_full_stop_entry_send_null_packet(obs_output_t *output);
void obs_encoder_full_stop_entry_unlock_interleaved(obs_output_t *output);
void obs_encoder_full_stop_entry_lock_callbacks(obs_encoder_t *encoder);
void obs_encoder_full_stop_entry_free_callbacks(obs_encoder_t *encoder);
void obs_encoder_full_stop_entry_unlock_callbacks(obs_encoder_t *encoder);
void obs_encoder_full_stop_entry_remove_connection(obs_encoder_t *encoder, bool shutdown);

bool obs_encoder_full_stop_entry_gpu_encode(const obs_encoder_t *encoder)
{
	return gpu_encode_available(encoder);
}

void obs_encoder_full_stop_entry_set_gpu_failed(obs_encoder_t *encoder)
{
	os_atomic_set_bool(&encoder->gpu_encode_failed, true);
}

void obs_encoder_full_stop_entry_lock_outputs(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->outputs_mutex);
}

void obs_encoder_full_stop_entry_unlock_outputs(obs_encoder_t *encoder)
{
	pthread_mutex_unlock(&encoder->outputs_mutex);
}

size_t obs_encoder_full_stop_entry_output_count(const obs_encoder_t *encoder)
{
	return encoder->outputs.num;
}

obs_output_t *obs_encoder_full_stop_entry_output(const obs_encoder_t *encoder, size_t idx)
{
	return encoder->outputs.array[idx];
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

void obs_encoder_full_stop_entry_lock_callbacks(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->callbacks_mutex);
}

void obs_encoder_full_stop_entry_free_callbacks(obs_encoder_t *encoder)
{
	da_free(encoder->callbacks);
}

void obs_encoder_full_stop_entry_unlock_callbacks(obs_encoder_t *encoder)
{
	pthread_mutex_unlock(&encoder->callbacks_mutex);
}

void obs_encoder_full_stop_entry_remove_connection(obs_encoder_t *encoder, bool shutdown)
{
	remove_connection(encoder, shutdown);
}
