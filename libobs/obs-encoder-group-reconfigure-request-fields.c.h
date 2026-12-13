#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust handle_encoder_group_reconfigure_request()
 * (#6704), the per-frame group reconfigure of a grouped video encoder: the
 * encoder's group, the group mutex, the group's reconfigure copies
 * (group_reconfig_get() and group_reconfig_set() of obs-encoder.c.h),
 * encoders.num, num_encoders_started and frame_rate_divisors_lcm, and the
 * encoder's last_reconfigure_request, last_handled_reconfigure_request,
 * cur_pts, timebase_num, frame_rate_divisor and reconfigure_requested. Rust
 * decides which are used and in which order. The reconfigure copies also
 * serve obs-encoder-group-reconfigure-request-support.c.h, which lets the
 * original run in the C reference's isolated group. Hidden in libobs: not
 * EXPORT. */
static inline struct obs_encoder_group_reconfig group_reconfig_get(const struct obs_encoder_group *group);
static inline void group_reconfig_set(struct obs_encoder_group *group,
				      const struct obs_encoder_group_reconfig *reconfig);

struct obs_encoder_group *obs_encoder_group_reconfigure_request_group(const struct obs_encoder *encoder);
struct obs_encoder_group *obs_encoder_group_reconfigure_request_group(const struct obs_encoder *encoder)
{
	return encoder->encoder_group;
}

void obs_encoder_group_reconfigure_request_lock_group(struct obs_encoder_group *group);
void obs_encoder_group_reconfigure_request_lock_group(struct obs_encoder_group *group)
{
	pthread_mutex_lock(&group->mutex);
}

void obs_encoder_group_reconfigure_request_unlock_group(struct obs_encoder_group *group);
void obs_encoder_group_reconfigure_request_unlock_group(struct obs_encoder_group *group)
{
	pthread_mutex_unlock(&group->mutex);
}

void obs_encoder_group_reconfigure_request_group_reconfig(const struct obs_encoder_group *group,
							  struct obs_encoder_group_reconfig *reconfig);
void obs_encoder_group_reconfigure_request_group_reconfig(const struct obs_encoder_group *group,
							  struct obs_encoder_group_reconfig *reconfig)
{
	*reconfig = group_reconfig_get(group);
}

void obs_encoder_group_reconfigure_request_set_group_reconfig(struct obs_encoder_group *group,
							      const struct obs_encoder_group_reconfig *reconfig);
void obs_encoder_group_reconfigure_request_set_group_reconfig(struct obs_encoder_group *group,
							      const struct obs_encoder_group_reconfig *reconfig)
{
	group_reconfig_set(group, reconfig);
}

size_t obs_encoder_group_reconfigure_request_group_encoders(const struct obs_encoder_group *group);
size_t obs_encoder_group_reconfigure_request_group_encoders(const struct obs_encoder_group *group)
{
	return group->encoders.num;
}

uint32_t obs_encoder_group_reconfigure_request_group_started(const struct obs_encoder_group *group);
uint32_t obs_encoder_group_reconfigure_request_group_started(const struct obs_encoder_group *group)
{
	return group->num_encoders_started;
}

uint32_t obs_encoder_group_reconfigure_request_group_lcm(const struct obs_encoder_group *group);
uint32_t obs_encoder_group_reconfigure_request_group_lcm(const struct obs_encoder_group *group)
{
	return group->frame_rate_divisors_lcm;
}

void obs_encoder_group_reconfigure_request_encoder_reconfig(const struct obs_encoder *encoder,
							    struct obs_encoder_reconfig *reconfig);
void obs_encoder_group_reconfigure_request_encoder_reconfig(const struct obs_encoder *encoder,
							    struct obs_encoder_reconfig *reconfig)
{
	reconfig->last_reconfigure_request = encoder->last_reconfigure_request;
	reconfig->last_handled_reconfigure_request = encoder->last_handled_reconfigure_request;
}

void obs_encoder_group_reconfigure_request_set_encoder_reconfig(struct obs_encoder *encoder,
								const struct obs_encoder_reconfig *reconfig);
void obs_encoder_group_reconfigure_request_set_encoder_reconfig(struct obs_encoder *encoder,
								const struct obs_encoder_reconfig *reconfig)
{
	encoder->last_reconfigure_request = reconfig->last_reconfigure_request;
	encoder->last_handled_reconfigure_request = reconfig->last_handled_reconfigure_request;
}

int64_t obs_encoder_group_reconfigure_request_cur_pts(const struct obs_encoder *encoder);
int64_t obs_encoder_group_reconfigure_request_cur_pts(const struct obs_encoder *encoder)
{
	return encoder->cur_pts;
}

uint32_t obs_encoder_group_reconfigure_request_timebase_num(const struct obs_encoder *encoder);
uint32_t obs_encoder_group_reconfigure_request_timebase_num(const struct obs_encoder *encoder)
{
	return encoder->timebase_num;
}

uint32_t obs_encoder_group_reconfigure_request_frame_rate_divisor(const struct obs_encoder *encoder);
uint32_t obs_encoder_group_reconfigure_request_frame_rate_divisor(const struct obs_encoder *encoder)
{
	return encoder->frame_rate_divisor;
}

void obs_encoder_group_reconfigure_request_request_reconfigure(struct obs_encoder *encoder);
void obs_encoder_group_reconfigure_request_request_reconfigure(struct obs_encoder *encoder)
{
	encoder->reconfigure_requested = true;
}
