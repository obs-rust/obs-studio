#include "libobs/build/libobs.pch.h"

/* The group reconfigure copies of obs-encoder.c.h that the original
 * handle_encoder_group_reconfigure_request() calls, for the C reference's
 * isolated group libobs.ported-encoder-group-reconfigure-request (#6704). Only
 * the reference uses them (#7706). */

static inline struct obs_encoder_group_reconfig group_reconfig_get(const struct obs_encoder_group *group)
{
	struct obs_encoder_group_reconfig reconfig;

	reconfig.reconfigure_request = group->reconfigure_request;
	reconfig.next_pts = group->next_pts;
	reconfig.encoders_updated_next_pts = group->encoders_updated_next_pts;
	reconfig.encoders_reconfigured = group->encoders_reconfigured;
	reconfig.reconfigure_again = group->reconfigure_again;
	return reconfig;
}

static inline void group_reconfig_set(struct obs_encoder_group *group,
				      const struct obs_encoder_group_reconfig *reconfig)
{
	group->reconfigure_request = reconfig->reconfigure_request;
	group->next_pts = reconfig->next_pts;
	group->encoders_updated_next_pts = reconfig->encoders_updated_next_pts;
	group->encoders_reconfigured = reconfig->encoders_reconfigured;
	group->reconfigure_again = reconfig->reconfigure_again;
}
