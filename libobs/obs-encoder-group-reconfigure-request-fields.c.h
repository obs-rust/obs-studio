#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust handle_encoder_group_reconfigure_request()
 * (#6704), the per-frame group reconfigure of a grouped video encoder: the
 * encoder's last_reconfigure_request, last_handled_reconfigure_request and
 * reconfigure_requested. Rust decides which are used and in which order. The
 * group, the timebase and divisor, and the pts have their own owners
 * (obs-encoder-group-fields.c.h, obs-encoder-timebase-fields.c.h,
 * obs-encoder-frames-fields.c.h, #7706).
 * Hidden in libobs: not EXPORT. */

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

void obs_encoder_group_reconfigure_request_request_reconfigure(struct obs_encoder *encoder);
void obs_encoder_group_reconfigure_request_request_reconfigure(struct obs_encoder *encoder)
{
	encoder->reconfigure_requested = true;
}
