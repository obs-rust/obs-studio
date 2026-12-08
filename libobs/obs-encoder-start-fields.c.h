#include "libobs/build/libobs.pch.h"

/* The encoder steps of obs_encoder_start() (#6282). The Rust core runs them in
 * the original's order and asks the ported lifecycle and type decisions; C
 * keeps the validity checks and their debug lines, the init and callbacks
 * mutexes, the callback search and push, the pause reset, add_connection()
 * and the plugin's request_keyframe(), so no layout is mirrored. Hidden in
 * libobs: not EXPORT. add_connection() (hidden, obs-output::encoder_add_connection,
 * #6307) and get_callback_idx() (obs-encoder.c.h) are called as they are;
 * the two entries for them also serve
 * obs-encoder-start-support.c.h, which lets the original run in the C
 * reference's isolated group. */
void add_connection(struct obs_encoder *encoder);
static inline size_t get_callback_idx(const struct obs_encoder *encoder, encoded_callback_t new_packet, void *param);

bool obs_encoder_start_entry_valid(const obs_encoder_t *encoder);
bool obs_encoder_start_entry_callback_valid(encoded_callback_t new_packet);
void obs_encoder_start_entry_lock_init(obs_encoder_t *encoder);
void obs_encoder_start_entry_unlock_init(obs_encoder_t *encoder);
bool obs_encoder_start_entry_has_data(const obs_encoder_t *encoder);
bool obs_encoder_start_entry_has_media(const obs_encoder_t *encoder);
void obs_encoder_start_entry_lock_callbacks(obs_encoder_t *encoder);
void obs_encoder_start_entry_unlock_callbacks(obs_encoder_t *encoder);
size_t obs_encoder_start_entry_callback_count(const obs_encoder_t *encoder);
size_t obs_encoder_start_entry_callback_idx(const obs_encoder_t *encoder, encoded_callback_t new_packet, void *param);
void obs_encoder_start_entry_push_callback(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param);
void obs_encoder_start_entry_unpause(obs_encoder_t *encoder);
void obs_encoder_start_entry_pause_reset(obs_encoder_t *encoder);
void obs_encoder_start_entry_clear_packet_times(obs_encoder_t *encoder);
void obs_encoder_start_entry_zero_pts(obs_encoder_t *encoder);
void obs_encoder_start_entry_add_connection(obs_encoder_t *encoder);
int obs_encoder_start_entry_type(const obs_encoder_t *encoder);
bool obs_encoder_start_entry_has_request_keyframe(const obs_encoder_t *encoder);
void obs_encoder_start_entry_request_keyframe(obs_encoder_t *encoder);

/* The original's debug line: "obs_encoder_start: Null 'encoder' parameter". */
bool obs_encoder_start_entry_valid(const obs_encoder_t *encoder)
{
	return obs_encoder_valid(encoder, "obs_encoder_start");
}

/* The original's debug line names the union member it checks:
 * "obs_encoder_start: Null 'new_packet_obj.obj' parameter". */
bool obs_encoder_start_entry_callback_valid(encoded_callback_t new_packet)
{
	union {
		void *obj;
		encoded_callback_t fn;
	} new_packet_obj = {.fn = new_packet};

	return obs_ptr_valid(new_packet_obj.obj, "obs_encoder_start");
}

void obs_encoder_start_entry_lock_init(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->init_mutex);
}

void obs_encoder_start_entry_unlock_init(obs_encoder_t *encoder)
{
	pthread_mutex_unlock(&encoder->init_mutex);
}

bool obs_encoder_start_entry_has_data(const obs_encoder_t *encoder)
{
	return encoder->context.data != NULL;
}

bool obs_encoder_start_entry_has_media(const obs_encoder_t *encoder)
{
	return encoder->media != NULL;
}

void obs_encoder_start_entry_lock_callbacks(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->callbacks_mutex);
}

void obs_encoder_start_entry_unlock_callbacks(obs_encoder_t *encoder)
{
	pthread_mutex_unlock(&encoder->callbacks_mutex);
}

size_t obs_encoder_start_entry_callback_count(const obs_encoder_t *encoder)
{
	return encoder->callbacks.num;
}

size_t obs_encoder_start_entry_callback_idx(const obs_encoder_t *encoder, encoded_callback_t new_packet, void *param)
{
	return get_callback_idx(encoder, new_packet, param);
}

void obs_encoder_start_entry_push_callback(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param)
{
	struct encoder_callback cb = {false, new_packet, param};
	da_push_back(encoder->callbacks, &cb);
}

void obs_encoder_start_entry_unpause(obs_encoder_t *encoder)
{
	os_atomic_set_bool(&encoder->paused, false);
}

void obs_encoder_start_entry_pause_reset(obs_encoder_t *encoder)
{
	pause_reset(&encoder->pause);
}

void obs_encoder_start_entry_clear_packet_times(obs_encoder_t *encoder)
{
	encoder->encoder_packet_times.num = 0;
}

void obs_encoder_start_entry_zero_pts(obs_encoder_t *encoder)
{
	encoder->cur_pts = 0;
}

void obs_encoder_start_entry_add_connection(obs_encoder_t *encoder)
{
	add_connection(encoder);
}

int obs_encoder_start_entry_type(const obs_encoder_t *encoder)
{
	return (int)encoder->info.type;
}

bool obs_encoder_start_entry_has_request_keyframe(const obs_encoder_t *encoder)
{
	return encoder->info.request_keyframe != NULL;
}

void obs_encoder_start_entry_request_keyframe(obs_encoder_t *encoder)
{
	encoder->info.request_keyframe(encoder->context.data);
}
