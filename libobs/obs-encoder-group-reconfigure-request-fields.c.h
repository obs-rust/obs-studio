#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust handle_encoder_group_reconfigure_request()
 * (#6704), the per-frame group reconfigure of a grouped video encoder: the
 * encoder's last_reconfigure_request, last_handled_reconfigure_request,
 * cur_pts, timebase_num, frame_rate_divisor and reconfigure_requested. Rust
 * decides which are used and in which order. The group has its own owner
 * (obs-encoder-group-fields.c.h, #7706). Hidden in libobs: not EXPORT. */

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
