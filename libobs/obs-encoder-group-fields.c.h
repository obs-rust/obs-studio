#include "libobs/build/libobs.pch.h"

/* What the Rust owner of an encoder group (obs-core,
 * ffi/encoder_group.rs, #7706) needs from C: where the member list,
 * an encoder's pointer to its group and the group's state are, and the group's
 * mutex. They stay in the C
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

struct obs_encoder_group_state obs_encoder_group_state(obs_encoder_group_t *group)
{
	return (struct obs_encoder_group_state){
		.destroy_on_stop = &group->destroy_on_stop,
		.num_encoders_started = &group->num_encoders_started,
		.start_timestamp = &group->start_timestamp,
		.frame_rate_divisors_lcm = &group->frame_rate_divisors_lcm,
		.reconfigure_request = &group->reconfigure_request,
		.next_pts = &group->next_pts,
		.encoders_updated_next_pts = &group->encoders_updated_next_pts,
		.encoders_reconfigured = &group->encoders_reconfigured,
		.reconfigure_again = &group->reconfigure_again,
	};
}

void obs_encoder_group_lock(obs_encoder_group_t *group)
{
	pthread_mutex_lock(&group->mutex);
}

void obs_encoder_group_unlock(obs_encoder_group_t *group)
{
	pthread_mutex_unlock(&group->mutex);
}
