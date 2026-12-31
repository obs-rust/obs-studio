#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-encoder.c.h that the original
 * remove_connection() calls, for the C reference's isolated group
 * libobs.ported-encoder-remove-connection (#6296). The GPU test forwards to the
 * live adapter obs-encoder-remove-connection-fields.c.h in libobs.core-output;
 * only the reference uses the reconfigure copies (#7706). receive_audio() and
 * receive_video() need no forward: they are not static in obs-encoder.c.h, so
 * the original disconnects the very callbacks add_connection() connected (the
 * media calls find them by address). */
bool obs_encoder_remove_connection_entry_gpu_encode(const obs_encoder_t *encoder);

static inline bool gpu_encode_available(const struct obs_encoder *encoder)
{
	return obs_encoder_remove_connection_entry_gpu_encode(encoder);
}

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
