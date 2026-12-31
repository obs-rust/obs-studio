#include "libobs/build/libobs.pch.h"

/* What the Rust owner of an encoder group's members (obs-core,
 * ffi/encoder_group.rs, #7706) needs from C: where the member list and an
 * encoder's pointer to its group are, and the group's mutex. They stay in the C
 * structs, because the unchanged C tests read and write them there.
 *
 * The mutex is locked here, not from Rust: on Windows, C and Rust can link
 * two pthread libraries with different mutex types. */

struct darray *obs_encoder_group_members(obs_encoder_group_t *group)
{
	return &group->encoders.da;
}

obs_encoder_group_t **obs_encoder_group_link(obs_encoder_t *encoder)
{
	return &encoder->encoder_group;
}

void obs_encoder_group_lock(obs_encoder_group_t *group)
{
	pthread_mutex_lock(&group->mutex);
}

void obs_encoder_group_unlock(obs_encoder_group_t *group)
{
	pthread_mutex_unlock(&group->mutex);
}
