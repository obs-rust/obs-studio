#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-encoder.c.h that the original
 * remove_connection() calls, for the C reference's isolated group
 * libobs.ported-encoder-remove-connection (#6296). They forward to the live
 * adapter obs-encoder-remove-connection-fields.c.h in libobs.core-output,
 * which calls the helpers themselves, so the original runs the same code as
 * before. receive_audio() and receive_video() need no forward: they are not
 * static in obs-encoder.c.h, so the original disconnects the very callbacks
 * add_connection() connected (the media calls find them by address). */
bool obs_encoder_remove_connection_entry_gpu_encode(const obs_encoder_t *encoder);
void obs_encoder_remove_connection_entry_group_reconfig(const struct obs_encoder_group *group,
							struct obs_encoder_group_reconfig *reconfig);
void obs_encoder_remove_connection_entry_set_group_reconfig(struct obs_encoder_group *group,
							    const struct obs_encoder_group_reconfig *reconfig);

static inline bool gpu_encode_available(const struct obs_encoder *encoder)
{
	return obs_encoder_remove_connection_entry_gpu_encode(encoder);
}

static inline struct obs_encoder_group_reconfig group_reconfig_get(const struct obs_encoder_group *group)
{
	struct obs_encoder_group_reconfig reconfig;
	obs_encoder_remove_connection_entry_group_reconfig(group, &reconfig);
	return reconfig;
}

static inline void group_reconfig_set(struct obs_encoder_group *group,
				      const struct obs_encoder_group_reconfig *reconfig)
{
	obs_encoder_remove_connection_entry_set_group_reconfig(group, reconfig);
}
