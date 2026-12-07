#include "libobs/build/libobs.pch.h"

/* The encoder steps of obs_encoder_stop() (#6277). The Rust core runs them in
 * the original's order and asks the ported lifecycle decisions; C keeps the
 * validity checks and their debug lines, the init, callbacks and group
 * mutexes, the callback search and erase, remove_connection(), the group's
 * fields and its destruction, so no layout is mirrored. Hidden in libobs: not
 * EXPORT. remove_connection() (hidden, obs-output::encoder_remove_connection,
 * #6296) and get_callback_idx() (obs-encoder.c.h) are called as they are;
 * the two entries for them also serve obs-encoder-stop-support.c.h, which
 * lets the original run in the C reference's isolated group. */
void remove_connection(struct obs_encoder *encoder, bool shutdown);
static inline size_t get_callback_idx(const struct obs_encoder *encoder, encoded_callback_t new_packet, void *param);
void obs_encoder_group_actually_destroy(obs_encoder_group_t *group);

bool obs_encoder_stop_entry_valid(const obs_encoder_t *encoder);
bool obs_encoder_stop_entry_callback_valid(encoded_callback_t new_packet);
void obs_encoder_stop_entry_lock_init(obs_encoder_t *encoder);
void obs_encoder_stop_entry_unlock_init(obs_encoder_t *encoder);
void obs_encoder_stop_entry_lock_callbacks(obs_encoder_t *encoder);
void obs_encoder_stop_entry_unlock_callbacks(obs_encoder_t *encoder);
size_t obs_encoder_stop_entry_callback_idx(const obs_encoder_t *encoder, encoded_callback_t new_packet, void *param);
void obs_encoder_stop_entry_erase_callback(obs_encoder_t *encoder, size_t idx);
size_t obs_encoder_stop_entry_callback_count(const obs_encoder_t *encoder);
void obs_encoder_stop_entry_remove_connection(obs_encoder_t *encoder, bool shutdown);
obs_encoder_group_t *obs_encoder_stop_entry_group(const obs_encoder_t *encoder);
void obs_encoder_stop_entry_lock_group(obs_encoder_group_t *group);
void obs_encoder_stop_entry_unlock_group(obs_encoder_group_t *group);
bool obs_encoder_stop_entry_destroy_on_stop(const obs_encoder_group_t *group);
uint32_t obs_encoder_stop_entry_group_started(const obs_encoder_group_t *group);
void obs_encoder_stop_entry_destroy_group(obs_encoder_group_t *group);

/* The original's debug line: "obs_encoder_stop: Null 'encoder' parameter". */
bool obs_encoder_stop_entry_valid(const obs_encoder_t *encoder)
{
	return obs_encoder_valid(encoder, "obs_encoder_stop");
}

/* The original's debug line names the union member it checks:
 * "obs_encoder_stop: Null 'new_packet_obj.obj' parameter". */
bool obs_encoder_stop_entry_callback_valid(encoded_callback_t new_packet)
{
	union {
		void *obj;
		encoded_callback_t fn;
	} new_packet_obj = {.fn = new_packet};

	return obs_ptr_valid(new_packet_obj.obj, "obs_encoder_stop");
}

void obs_encoder_stop_entry_lock_init(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->init_mutex);
}

void obs_encoder_stop_entry_unlock_init(obs_encoder_t *encoder)
{
	pthread_mutex_unlock(&encoder->init_mutex);
}

void obs_encoder_stop_entry_lock_callbacks(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->callbacks_mutex);
}

void obs_encoder_stop_entry_unlock_callbacks(obs_encoder_t *encoder)
{
	pthread_mutex_unlock(&encoder->callbacks_mutex);
}

size_t obs_encoder_stop_entry_callback_idx(const obs_encoder_t *encoder, encoded_callback_t new_packet, void *param)
{
	return get_callback_idx(encoder, new_packet, param);
}

void obs_encoder_stop_entry_erase_callback(obs_encoder_t *encoder, size_t idx)
{
	da_erase(encoder->callbacks, idx);
}

size_t obs_encoder_stop_entry_callback_count(const obs_encoder_t *encoder)
{
	return encoder->callbacks.num;
}

void obs_encoder_stop_entry_remove_connection(obs_encoder_t *encoder, bool shutdown)
{
	remove_connection(encoder, shutdown);
}

obs_encoder_group_t *obs_encoder_stop_entry_group(const obs_encoder_t *encoder)
{
	return encoder->encoder_group;
}

void obs_encoder_stop_entry_lock_group(obs_encoder_group_t *group)
{
	pthread_mutex_lock(&group->mutex);
}

void obs_encoder_stop_entry_unlock_group(obs_encoder_group_t *group)
{
	pthread_mutex_unlock(&group->mutex);
}

bool obs_encoder_stop_entry_destroy_on_stop(const obs_encoder_group_t *group)
{
	return group->destroy_on_stop;
}

uint32_t obs_encoder_stop_entry_group_started(const obs_encoder_group_t *group)
{
	return group->num_encoders_started;
}

/* Takes the group with its mutex held and releases it, as the original's
 * call does. */
void obs_encoder_stop_entry_destroy_group(obs_encoder_group_t *group)
{
	obs_encoder_group_actually_destroy(group);
}
