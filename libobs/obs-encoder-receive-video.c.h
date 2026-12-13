#include "libobs/build/libobs.pch.h"

/* The raw-video callback of a non-texture encoder: the group and paired
 * start waits, the pause check, the group reconfigure, the frame and its pts
 * step. add_connection() connects it and remove_connection() disconnects it
 * by address. */

void handle_encoder_group_reconfigure_request(obs_encoder_t *encoder);
void receive_video(void *param, struct video_data *frame);

static const char *receive_video_name = "receive_video";
void receive_video(void *param, struct video_data *frame)
{
	profile_start(receive_video_name);

	struct obs_encoder *encoder = param;
	struct encoder_frame enc_frame;

	if (encoder->encoder_group && !encoder->start_ts) {
		struct obs_encoder_group *group = encoder->encoder_group;
		bool ready = false;
		pthread_mutex_lock(&group->mutex);
		ready = obs_encoder_audio_start_group_ready(group->start_timestamp, frame->timestamp);
		pthread_mutex_unlock(&group->mutex);
		if (!ready)
			goto wait_for_audio;
	}

	if (!os_atomic_load_bool(&encoder->first_received) && encoder->paired_encoders.num) {
		for (size_t i = 0; i < encoder->paired_encoders.num; i++) {
			obs_encoder_t *paired = obs_weak_encoder_get_encoder(encoder->paired_encoders.array[i]);
			if (!paired)
				continue;

			if (!os_atomic_load_bool(&paired->first_received) ||
			    obs_encoder_audio_start_paired_late(paired->first_raw_ts, frame->timestamp)) {
				obs_encoder_release(paired);
				goto wait_for_audio;
			}

			obs_encoder_release(paired);
		}
	}

	if (video_pause_check(&encoder->pause, frame->timestamp))
		goto wait_for_audio;

	handle_encoder_group_reconfigure_request(encoder);

	memset(&enc_frame, 0, sizeof(struct encoder_frame));

	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		enc_frame.data[i] = frame->data[i];
		enc_frame.linesize[i] = frame->linesize[i];
	}

	if (!encoder->start_ts) {
		encoder->start_ts = frame->timestamp;
		os_atomic_set_bool(&encoder->start_ts_set, true);
	}

	enc_frame.frames = 1;
	enc_frame.pts = encoder->cur_pts;

	if (do_encode(encoder, &enc_frame, &frame->timestamp))
		encoder->cur_pts = obs_encoder_audio_start_video_pts(encoder->cur_pts, encoder->timebase_num,
								     encoder->frame_rate_divisor);

wait_for_audio:
	profile_end(receive_video_name);
}
