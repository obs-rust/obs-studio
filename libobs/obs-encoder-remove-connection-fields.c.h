#include "libobs/build/libobs.pch.h"

/* The encoder steps of remove_connection() (#6296). The Rust core runs them in
 * the original's order; C keeps the type, the media calls with receive_audio()
 * and receive_video(), gpu_encode_available(), obs_encoder_shutdown() and the
 * encoder's flags, so no layout is mirrored. The group has its own owner
 * (obs-encoder-group-fields.c.h, #7706). Hidden in libobs: not EXPORT.
 * gpu_encode_available(), receive_audio() and receive_video() stay in
 * obs-encoder.c.h; the entry for gpu_encode_available() also serves
 * obs-encoder-remove-connection-support.c.h, which lets the original run in the
 * C reference's isolated group (the two receive callbacks are not static, so it
 * disconnects the ones add_connection() connected). */
static inline bool gpu_encode_available(const struct obs_encoder *encoder);
void receive_audio(void *param, size_t mix_idx, struct audio_data *in);
void receive_video(void *param, struct video_data *frame);

int obs_encoder_remove_connection_entry_type(const obs_encoder_t *encoder);
void obs_encoder_remove_connection_entry_disconnect_audio(obs_encoder_t *encoder);
bool obs_encoder_remove_connection_entry_gpu_encode(const obs_encoder_t *encoder);
void obs_encoder_remove_connection_entry_stop_gpu_encode(obs_encoder_t *encoder);
void obs_encoder_remove_connection_entry_stop_raw_video(obs_encoder_t *encoder);
void obs_encoder_remove_connection_entry_shutdown(obs_encoder_t *encoder);
void obs_encoder_remove_connection_entry_clear_initialized(obs_encoder_t *encoder);
void obs_encoder_remove_connection_entry_set_inactive(obs_encoder_t *encoder);

int obs_encoder_remove_connection_entry_type(const obs_encoder_t *encoder)
{
	return (int)encoder->info.type;
}

void obs_encoder_remove_connection_entry_disconnect_audio(obs_encoder_t *encoder)
{
	audio_output_disconnect(encoder->media, encoder->mixer_idx, receive_audio, encoder);
}

bool obs_encoder_remove_connection_entry_gpu_encode(const obs_encoder_t *encoder)
{
	return gpu_encode_available(encoder);
}

void obs_encoder_remove_connection_entry_stop_gpu_encode(obs_encoder_t *encoder)
{
	stop_gpu_encode(encoder);
}

void obs_encoder_remove_connection_entry_stop_raw_video(obs_encoder_t *encoder)
{
	stop_raw_video(encoder->media, receive_video, encoder);
}

void obs_encoder_remove_connection_entry_shutdown(obs_encoder_t *encoder)
{
	obs_encoder_shutdown(encoder);
}

void obs_encoder_remove_connection_entry_clear_initialized(obs_encoder_t *encoder)
{
	encoder->initialized = false;
}

void obs_encoder_remove_connection_entry_set_inactive(obs_encoder_t *encoder)
{
	os_atomic_set_bool(&encoder->active, false);
}
