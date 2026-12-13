#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust receive_video() (#6693), the raw-video
 * callback of a non-texture encoder: the receive_video profiler scope, the
 * frame's timestamp, the encoder's group, start_ts, start_ts_set,
 * first_received, paired_encoders, cur_pts, timebase_num and
 * frame_rate_divisor, the group mutex and start_timestamp, the strong
 * reference and the first_received and first_raw_ts of a paired encoder,
 * video_pause_check(), handle_encoder_group_reconfigure_request(), the
 * encode frame's planes, frames and pts, and do_encode() with the frame's
 * timestamp. Rust decides which are used and in which order, and computes
 * the group wait, the paired wait and the pts step. Hidden in libobs: not
 * EXPORT. */

void handle_encoder_group_reconfigure_request(obs_encoder_t *encoder);

static const char *obs_encoder_receive_video_name = "receive_video";

void obs_encoder_receive_video_profile_start(void);
void obs_encoder_receive_video_profile_start(void)
{
	profile_start(obs_encoder_receive_video_name);
}

void obs_encoder_receive_video_profile_end(void);
void obs_encoder_receive_video_profile_end(void)
{
	profile_end(obs_encoder_receive_video_name);
}

uint64_t obs_encoder_receive_video_timestamp(const struct video_data *frame);
uint64_t obs_encoder_receive_video_timestamp(const struct video_data *frame)
{
	return frame->timestamp;
}

bool obs_encoder_receive_video_has_group(const struct obs_encoder *encoder);
bool obs_encoder_receive_video_has_group(const struct obs_encoder *encoder)
{
	return encoder->encoder_group != NULL;
}

uint64_t obs_encoder_receive_video_start_ts(const struct obs_encoder *encoder);
uint64_t obs_encoder_receive_video_start_ts(const struct obs_encoder *encoder)
{
	return encoder->start_ts;
}

void obs_encoder_receive_video_group_lock(struct obs_encoder *encoder);
void obs_encoder_receive_video_group_lock(struct obs_encoder *encoder)
{
	pthread_mutex_lock(&encoder->encoder_group->mutex);
}

uint64_t obs_encoder_receive_video_group_start(const struct obs_encoder *encoder);
uint64_t obs_encoder_receive_video_group_start(const struct obs_encoder *encoder)
{
	return encoder->encoder_group->start_timestamp;
}

void obs_encoder_receive_video_group_unlock(struct obs_encoder *encoder);
void obs_encoder_receive_video_group_unlock(struct obs_encoder *encoder)
{
	pthread_mutex_unlock(&encoder->encoder_group->mutex);
}

bool obs_encoder_receive_video_first_received(struct obs_encoder *encoder);
bool obs_encoder_receive_video_first_received(struct obs_encoder *encoder)
{
	return os_atomic_load_bool(&encoder->first_received);
}

size_t obs_encoder_receive_video_paired_count(const struct obs_encoder *encoder);
size_t obs_encoder_receive_video_paired_count(const struct obs_encoder *encoder)
{
	return encoder->paired_encoders.num;
}

/* A strong reference to paired encoder index, or NULL when it is gone. */
obs_encoder_t *obs_encoder_receive_video_paired_get(struct obs_encoder *encoder, size_t index);
obs_encoder_t *obs_encoder_receive_video_paired_get(struct obs_encoder *encoder, size_t index)
{
	return obs_weak_encoder_get_encoder(encoder->paired_encoders.array[index]);
}

bool obs_encoder_receive_video_paired_first_received(struct obs_encoder *paired);
bool obs_encoder_receive_video_paired_first_received(struct obs_encoder *paired)
{
	return os_atomic_load_bool(&paired->first_received);
}

uint64_t obs_encoder_receive_video_paired_first_raw_ts(const struct obs_encoder *paired);
uint64_t obs_encoder_receive_video_paired_first_raw_ts(const struct obs_encoder *paired)
{
	return paired->first_raw_ts;
}

void obs_encoder_receive_video_paired_release(struct obs_encoder *paired);
void obs_encoder_receive_video_paired_release(struct obs_encoder *paired)
{
	obs_encoder_release(paired);
}

bool obs_encoder_receive_video_pause_check(struct obs_encoder *encoder, uint64_t timestamp);
bool obs_encoder_receive_video_pause_check(struct obs_encoder *encoder, uint64_t timestamp)
{
	return video_pause_check(&encoder->pause, timestamp);
}

void obs_encoder_receive_video_group_reconfigure(struct obs_encoder *encoder);
void obs_encoder_receive_video_group_reconfigure(struct obs_encoder *encoder)
{
	handle_encoder_group_reconfigure_request(encoder);
}

/* enc_frame zeroed, with the frame's planes. */
void obs_encoder_receive_video_frame_planes(struct encoder_frame *enc_frame, const struct video_data *frame);
void obs_encoder_receive_video_frame_planes(struct encoder_frame *enc_frame, const struct video_data *frame)
{
	memset(enc_frame, 0, sizeof(struct encoder_frame));

	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		enc_frame->data[i] = frame->data[i];
		enc_frame->linesize[i] = frame->linesize[i];
	}
}

void obs_encoder_receive_video_set_start_ts(struct obs_encoder *encoder, uint64_t start_ts);
void obs_encoder_receive_video_set_start_ts(struct obs_encoder *encoder, uint64_t start_ts)
{
	encoder->start_ts = start_ts;
}

void obs_encoder_receive_video_mark_start_ts_set(struct obs_encoder *encoder);
void obs_encoder_receive_video_mark_start_ts_set(struct obs_encoder *encoder)
{
	os_atomic_set_bool(&encoder->start_ts_set, true);
}

int64_t obs_encoder_receive_video_cur_pts(const struct obs_encoder *encoder);
int64_t obs_encoder_receive_video_cur_pts(const struct obs_encoder *encoder)
{
	return encoder->cur_pts;
}

void obs_encoder_receive_video_frame_pts(struct encoder_frame *enc_frame, int64_t pts);
void obs_encoder_receive_video_frame_pts(struct encoder_frame *enc_frame, int64_t pts)
{
	enc_frame->frames = 1;
	enc_frame->pts = pts;
}

/* do_encode() of enc_frame with the frame's own timestamp. */
bool obs_encoder_receive_video_encode(struct obs_encoder *encoder, struct encoder_frame *enc_frame,
				      struct video_data *frame);
bool obs_encoder_receive_video_encode(struct obs_encoder *encoder, struct encoder_frame *enc_frame,
				      struct video_data *frame)
{
	return do_encode(encoder, enc_frame, &frame->timestamp);
}

uint32_t obs_encoder_receive_video_timebase_num(const struct obs_encoder *encoder);
uint32_t obs_encoder_receive_video_timebase_num(const struct obs_encoder *encoder)
{
	return encoder->timebase_num;
}

uint32_t obs_encoder_receive_video_frame_rate_divisor(const struct obs_encoder *encoder);
uint32_t obs_encoder_receive_video_frame_rate_divisor(const struct obs_encoder *encoder)
{
	return encoder->frame_rate_divisor;
}

void obs_encoder_receive_video_set_cur_pts(struct obs_encoder *encoder, int64_t pts);
void obs_encoder_receive_video_set_cur_pts(struct obs_encoder *encoder, int64_t pts)
{
	encoder->cur_pts = pts;
}
