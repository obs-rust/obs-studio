#include "libobs/build/libobs.pch.h"

/* Private encoder and encoder-group layout for the Rust
 * obs_encoder_set_group() (obs-encoder::set_group): the validity check, the
 * encoder's back-pointer, each group's mutex and started count, the encoder
 * darray edits and the reference pair. The safe core decides the order and
 * when each mutex is taken, so no two group mutexes are ever held together. */

bool obs_encoder_set_group_valid(const obs_encoder_t *encoder);
bool obs_encoder_set_group_valid(const obs_encoder_t *encoder)
{
	return obs_encoder_valid(encoder, "obs_encoder_set_group");
}

obs_encoder_group_t *obs_encoder_set_group_group_of(const obs_encoder_t *encoder);
obs_encoder_group_t *obs_encoder_set_group_group_of(const obs_encoder_t *encoder)
{
	return encoder->encoder_group;
}

void obs_encoder_set_group_lock(obs_encoder_group_t *group);
void obs_encoder_set_group_lock(obs_encoder_group_t *group)
{
	pthread_mutex_lock(&group->mutex);
}

void obs_encoder_set_group_unlock(obs_encoder_group_t *group);
void obs_encoder_set_group_unlock(obs_encoder_group_t *group)
{
	pthread_mutex_unlock(&group->mutex);
}

uint32_t obs_encoder_set_group_started(const obs_encoder_group_t *group);
uint32_t obs_encoder_set_group_started(const obs_encoder_group_t *group)
{
	return group->num_encoders_started;
}

void obs_encoder_set_group_erase(obs_encoder_group_t *group, obs_encoder_t *encoder);
void obs_encoder_set_group_erase(obs_encoder_group_t *group, obs_encoder_t *encoder)
{
	da_erase_item(group->encoders, &encoder);
}

void obs_encoder_set_group_clear(obs_encoder_t *encoder);
void obs_encoder_set_group_clear(obs_encoder_t *encoder)
{
	encoder->encoder_group = NULL;
}

void obs_encoder_set_group_release(obs_encoder_t *encoder);
void obs_encoder_set_group_release(obs_encoder_t *encoder)
{
	obs_encoder_release(encoder);
}

obs_encoder_t *obs_encoder_set_group_get_ref(obs_encoder_t *encoder);
obs_encoder_t *obs_encoder_set_group_get_ref(obs_encoder_t *encoder)
{
	return obs_encoder_get_ref(encoder);
}

void obs_encoder_set_group_push_back(obs_encoder_group_t *group, obs_encoder_t *reference);
void obs_encoder_set_group_push_back(obs_encoder_group_t *group, obs_encoder_t *reference)
{
	da_push_back(group->encoders, &reference);
}

void obs_encoder_set_group_set(obs_encoder_t *encoder, obs_encoder_group_t *group);
void obs_encoder_set_group_set(obs_encoder_t *encoder, obs_encoder_group_t *group)
{
	encoder->encoder_group = group;
}
