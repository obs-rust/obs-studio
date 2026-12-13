#include "libobs/build/libobs.pch.h"

/* The group reconfigure copies of obs-encoder.c.h that the original
 * handle_encoder_group_reconfigure_request() calls, for the C reference's
 * isolated group libobs.ported-encoder-group-reconfigure-request (#6704).
 * They forward to the live adapter
 * obs-encoder-group-reconfigure-request-fields.c.h in libobs.core-output,
 * which calls the copies themselves, so the original runs the same code as
 * before. */
void obs_encoder_group_reconfigure_request_group_reconfig(const struct obs_encoder_group *group,
							  struct obs_encoder_group_reconfig *reconfig);
void obs_encoder_group_reconfigure_request_set_group_reconfig(struct obs_encoder_group *group,
							      const struct obs_encoder_group_reconfig *reconfig);

static inline struct obs_encoder_group_reconfig group_reconfig_get(const struct obs_encoder_group *group)
{
	struct obs_encoder_group_reconfig reconfig;
	obs_encoder_group_reconfigure_request_group_reconfig(group, &reconfig);
	return reconfig;
}

static inline void group_reconfig_set(struct obs_encoder_group *group,
				      const struct obs_encoder_group_reconfig *reconfig)
{
	obs_encoder_group_reconfigure_request_set_group_reconfig(group, reconfig);
}
