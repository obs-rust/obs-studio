#include "libobs/build/libobs.pch.h"

/* remove_connection(), the disconnect both stop paths end with:
 * obs_encoder_stop() with shutdown true when the last callback goes, and
 * full_stop() with shutdown false on an encode error (#6296).
 * gpu_encode_available(), receive_audio(), receive_video() and the group
 * reconfigure copies stay in obs-encoder.c.h, later in the unit. */
#define set_encoder_active(encoder, val) os_atomic_set_bool(&encoder->active, val)

static inline bool gpu_encode_available(const struct obs_encoder *encoder);
void receive_audio(void *param, size_t mix_idx, struct audio_data *in);
void receive_video(void *param, struct video_data *frame);
static inline struct obs_encoder_group_reconfig group_reconfig_get(const struct obs_encoder_group *group);
static inline void group_reconfig_set(struct obs_encoder_group *group,
				      const struct obs_encoder_group_reconfig *reconfig);

void obs_encoder_group_actually_destroy(obs_encoder_group_t *group);
void remove_connection(struct obs_encoder *encoder, bool shutdown);
void remove_connection(struct obs_encoder *encoder, bool shutdown)
{
	if (!obs_encoder_bind_not_audio((int)encoder->info.type)) {
		audio_output_disconnect(encoder->media, encoder->mixer_idx, receive_audio, encoder);
	} else {
		if (gpu_encode_available(encoder)) {
			stop_gpu_encode(encoder);
		} else {
			stop_raw_video(encoder->media, receive_video, encoder);
		}
	}

	if (encoder->encoder_group) {
		struct obs_encoder_group *group = encoder->encoder_group;
		pthread_mutex_lock(&group->mutex);
		uint32_t started = obs_encoder_lifecycle_started_dec(group->num_encoders_started);
		group->num_encoders_started = started;
		if (obs_encoder_lifecycle_group_idle(started)) {
			group->start_timestamp = 0;
			group->frame_rate_divisors_lcm = 1;

			struct obs_encoder_group_reconfig reconfig = group_reconfig_get(group);
			obs_encoder_group_reconfig_reset(&reconfig);
			group_reconfig_set(group, &reconfig);
		}
		pthread_mutex_unlock(&group->mutex);
	}

	/* obs_encoder_shutdown locks init_mutex, so don't call it on encode
	 * errors, otherwise you can get a deadlock with outputs when they end
	 * data capture, which will lock init_mutex and the video callback
	 * mutex in the reverse order.  instead, call shutdown before starting
	 * up again */
	if (shutdown)
		obs_encoder_shutdown(encoder);
	encoder->initialized = false;

	set_encoder_active(encoder, false);
}

#undef set_encoder_active
