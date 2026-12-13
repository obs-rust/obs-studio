#include "libobs/build/libobs.pch.h"

/* The per-frame group reconfigure of a grouped video encoder, called by
 * receive_video() and the GPU encode thread. The decision is
 * obs_encoder_group_reconfig_frame() (obs-encoder-group-reconfig.h); the group
 * reconfigure copies stay in obs-encoder.c.h, shared with obs_encoder_update()
 * and remove_connection(). */
static inline struct obs_encoder_group_reconfig group_reconfig_get(const struct obs_encoder_group *group);
static inline void group_reconfig_set(struct obs_encoder_group *group,
				      const struct obs_encoder_group_reconfig *reconfig);

void handle_encoder_group_reconfigure_request(obs_encoder_t *encoder);
void handle_encoder_group_reconfigure_request(obs_encoder_t *encoder)
{
	if (!encoder->encoder_group)
		return;

	struct obs_encoder_group *group = encoder->encoder_group;
	pthread_mutex_lock(&group->mutex);
	struct obs_encoder_group_reconfig reconfig = group_reconfig_get(group);
	struct obs_encoder_reconfig encoder_reconfig = {
		.last_reconfigure_request = encoder->last_reconfigure_request,
		.last_handled_reconfigure_request = encoder->last_handled_reconfigure_request,
	};
	if (obs_encoder_group_reconfig_frame(&reconfig, group->encoders.num, group->num_encoders_started,
					     group->frame_rate_divisors_lcm, &encoder_reconfig, encoder->cur_pts,
					     encoder->timebase_num, encoder->frame_rate_divisor))
		encoder->reconfigure_requested = true;
	encoder->last_reconfigure_request = encoder_reconfig.last_reconfigure_request;
	encoder->last_handled_reconfigure_request = encoder_reconfig.last_handled_reconfigure_request;
	group_reconfig_set(group, &reconfig);
	pthread_mutex_unlock(&group->mutex);
}
