#include "libobs/build/libobs.pch.h"

/* add_connection(), the connect obs_encoder_start() runs when the first
 * callback is added (#6307). get_audio_info(), get_video_info(),
 * gpu_encode_available(), receive_audio() and receive_video() stay in
 * obs-encoder.c.h, later in the unit. Not static: hybrid libobs has the
 * hidden Rust export (obs-output::encoder_add_connection) instead, and the C
 * reference builds this original in its own group. */
#define set_encoder_active(encoder, val) os_atomic_set_bool(&encoder->active, val)

static inline void get_audio_info(const struct obs_encoder *encoder, struct audio_convert_info *info);
static inline void get_video_info(struct obs_encoder *encoder, struct video_scale_info *info);
static inline bool gpu_encode_available(const struct obs_encoder *encoder);
void receive_audio(void *param, size_t mix_idx, struct audio_data *in);
void receive_video(void *param, struct video_data *frame);

void add_connection(struct obs_encoder *encoder);
void add_connection(struct obs_encoder *encoder)
{
	if (!obs_encoder_bind_not_audio((int)encoder->info.type)) {
		struct audio_convert_info audio_info = {0};
		get_audio_info(encoder, &audio_info);

		audio_output_connect(encoder->media, encoder->mixer_idx, &audio_info, receive_audio, encoder);
	} else {
		struct video_scale_info info = {0};
		get_video_info(encoder, &info);

		if (gpu_encode_available(encoder)) {
			start_gpu_encode(encoder);
		} else {
			start_raw_video(encoder->media, &info, encoder->frame_rate_divisor, receive_video, encoder);
		}
	}

	if (encoder->encoder_group) {
		pthread_mutex_lock(&encoder->encoder_group->mutex);
		if (obs_encoder_lifecycle_lcm_unset(encoder->encoder_group->frame_rate_divisors_lcm))
			encoder->encoder_group->frame_rate_divisors_lcm = 1;

		/* The Least Common Multiple (LCM) of all frame rate divisors determines the alignment boundary
		 * for group reconfiguration. When DBR triggers a bitrate change via obs_encoder_update, all
		 * encoders in the group must reconfigure on the same frame to produce synchronized keyframes.
		 * The LCM gives the next PTS where all encoders will have a frame simultaneously (e.g., if one
		 * encoder runs at 60fps and another at 30fps, reconfiguration can only occur on every 2nd frame
		 * of the 60fps encoder).
		 */
		encoder->encoder_group->frame_rate_divisors_lcm = obs_encoder_group_reconfig_lcm(
			encoder->encoder_group->frame_rate_divisors_lcm, encoder->frame_rate_divisor);

		uint32_t started = obs_encoder_lifecycle_started_inc(encoder->encoder_group->num_encoders_started);
		encoder->encoder_group->num_encoders_started = started;
		bool ready = obs_encoder_lifecycle_group_ready(started, encoder->encoder_group->encoders.num);
		pthread_mutex_unlock(&encoder->encoder_group->mutex);
		if (ready)
			add_ready_encoder_group(encoder);
	}

	set_encoder_active(encoder, true);
}

#undef set_encoder_active
