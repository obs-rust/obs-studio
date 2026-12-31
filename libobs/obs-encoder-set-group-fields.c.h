#include "libobs/build/libobs.pch.h"

/* What the Rust obs_encoder_set_group() (obs-encoder::set_group) needs from C
 * besides the owner of a group's members (obs-encoder-group-fields.c.h, #7706):
 * the validity check, a group's started count and the reference pair. The safe
 * core decides the order and when each group is locked, so no two group mutexes
 * are ever held together. */

bool obs_encoder_set_group_valid(const obs_encoder_t *encoder);
bool obs_encoder_set_group_valid(const obs_encoder_t *encoder)
{
	return obs_encoder_valid(encoder, "obs_encoder_set_group");
}

uint32_t obs_encoder_set_group_started(const obs_encoder_group_t *group);
uint32_t obs_encoder_set_group_started(const obs_encoder_group_t *group)
{
	return group->num_encoders_started;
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
