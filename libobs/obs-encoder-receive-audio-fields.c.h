#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust receive_audio() (#6696), the raw-audio
 * callback of an audio encoder: the receive_audio and buffer_audio profiler
 * scopes, the call's copy of the packet (its timestamp and frames, and the
 * pause check on it), the encoder's first_received, first_raw_ts, planes,
 * samplerate, blocksize, start_ts, framesize, framesize_bytes and cur_pts,
 * the strong reference to paired encoder 0 with its start_ts_set and
 * start_ts, the input deques (free, size, push, pop, and the take of their
 * data that start_from_buffer() replays and frees), the output buffers, the
 * encode frame and do_encode() with no timestamp. Rust decides which are
 * used and in which order, and computes the start alignment, the sizes and
 * the pts step. Hidden in libobs: not EXPORT. */

static const char *obs_encoder_receive_audio_name = "receive_audio";
static const char *obs_encoder_receive_audio_buffer_name = "buffer_audio";

void obs_encoder_receive_audio_profile_start(void);
void obs_encoder_receive_audio_profile_start(void)
{
	profile_start(obs_encoder_receive_audio_name);
}

void obs_encoder_receive_audio_profile_end(void);
void obs_encoder_receive_audio_profile_end(void)
{
	profile_end(obs_encoder_receive_audio_name);
}

void obs_encoder_receive_audio_buffer_profile_start(void);
void obs_encoder_receive_audio_buffer_profile_start(void)
{
	profile_start(obs_encoder_receive_audio_buffer_name);
}

void obs_encoder_receive_audio_buffer_profile_end(void);
void obs_encoder_receive_audio_buffer_profile_end(void)
{
	profile_end(obs_encoder_receive_audio_buffer_name);
}

/* audio = *in: the call's own copy, which the pause check can cut. */
void obs_encoder_receive_audio_copy_packet(struct audio_data *audio, const struct audio_data *in);
void obs_encoder_receive_audio_copy_packet(struct audio_data *audio, const struct audio_data *in)
{
	*audio = *in;
}

uint64_t obs_encoder_receive_audio_timestamp(const struct audio_data *audio);
uint64_t obs_encoder_receive_audio_timestamp(const struct audio_data *audio)
{
	return audio->timestamp;
}

uint32_t obs_encoder_receive_audio_frames(const struct audio_data *audio);
uint32_t obs_encoder_receive_audio_frames(const struct audio_data *audio)
{
	return audio->frames;
}

bool obs_encoder_receive_audio_first_received(struct obs_encoder *encoder);
bool obs_encoder_receive_audio_first_received(struct obs_encoder *encoder)
{
	return os_atomic_load_bool(&encoder->first_received);
}

void obs_encoder_receive_audio_set_first_raw_ts(struct obs_encoder *encoder, uint64_t timestamp);
void obs_encoder_receive_audio_set_first_raw_ts(struct obs_encoder *encoder, uint64_t timestamp)
{
	encoder->first_raw_ts = timestamp;
}

void obs_encoder_receive_audio_mark_first_received(struct obs_encoder *encoder);
void obs_encoder_receive_audio_mark_first_received(struct obs_encoder *encoder)
{
	os_atomic_set_bool(&encoder->first_received, true);
}

size_t obs_encoder_receive_audio_planes(const struct obs_encoder *encoder);
size_t obs_encoder_receive_audio_planes(const struct obs_encoder *encoder)
{
	return encoder->planes;
}

void obs_encoder_receive_audio_input_free(struct obs_encoder *encoder, size_t plane);
void obs_encoder_receive_audio_input_free(struct obs_encoder *encoder, size_t plane)
{
	deque_free(&encoder->audio_input_buffer[plane]);
}

uint32_t obs_encoder_receive_audio_samplerate(const struct obs_encoder *encoder);
uint32_t obs_encoder_receive_audio_samplerate(const struct obs_encoder *encoder)
{
	return encoder->samplerate;
}

/* audio-io hands encoders planar float. */
bool obs_encoder_receive_audio_pause_check(struct obs_encoder *encoder, struct audio_data *audio, uint32_t samplerate);
bool obs_encoder_receive_audio_pause_check(struct obs_encoder *encoder, struct audio_data *audio, uint32_t samplerate)
{
	return audio_pause_check(&encoder->pause, audio, samplerate, sizeof(float));
}

size_t obs_encoder_receive_audio_blocksize(const struct obs_encoder *encoder);
size_t obs_encoder_receive_audio_blocksize(const struct obs_encoder *encoder)
{
	return encoder->blocksize;
}

size_t obs_encoder_receive_audio_paired_count(const struct obs_encoder *encoder);
size_t obs_encoder_receive_audio_paired_count(const struct obs_encoder *encoder)
{
	return encoder->paired_encoders.num;
}

/* A strong reference to paired encoder 0, or NULL when it is gone. */
obs_encoder_t *obs_encoder_receive_audio_paired_get(struct obs_encoder *encoder);
obs_encoder_t *obs_encoder_receive_audio_paired_get(struct obs_encoder *encoder)
{
	return obs_weak_encoder_get_encoder(encoder->paired_encoders.array[0]);
}

bool obs_encoder_receive_audio_paired_start_ts_set(struct obs_encoder *paired);
bool obs_encoder_receive_audio_paired_start_ts_set(struct obs_encoder *paired)
{
	return os_atomic_load_bool(&paired->start_ts_set);
}

/* The field the Rust step loads atomically: the paired encoder's shutdown
 * can be storing 0 into it (#7094). */
const uint64_t *obs_encoder_receive_audio_paired_start_ts(const struct obs_encoder *paired);
const uint64_t *obs_encoder_receive_audio_paired_start_ts(const struct obs_encoder *paired)
{
	return &paired->start_ts;
}

/* obs_encoder_release() of the one held, NULL when none. */
void obs_encoder_receive_audio_paired_release(struct obs_encoder *paired);
void obs_encoder_receive_audio_paired_release(struct obs_encoder *paired)
{
	obs_encoder_release(paired);
}

uint64_t obs_encoder_receive_audio_start_ts(const struct obs_encoder *encoder);
uint64_t obs_encoder_receive_audio_start_ts(const struct obs_encoder *encoder)
{
	return encoder->start_ts;
}

void obs_encoder_receive_audio_set_start_ts(struct obs_encoder *encoder, uint64_t start_ts);
void obs_encoder_receive_audio_set_start_ts(struct obs_encoder *encoder, uint64_t start_ts)
{
	encoder->start_ts = start_ts;
}

uint64_t obs_encoder_receive_audio_first_raw_ts(const struct obs_encoder *encoder);
uint64_t obs_encoder_receive_audio_first_raw_ts(const struct obs_encoder *encoder)
{
	return encoder->first_raw_ts;
}

size_t obs_encoder_receive_audio_input_size(const struct obs_encoder *encoder);
size_t obs_encoder_receive_audio_input_size(const struct obs_encoder *encoder)
{
	return encoder->audio_input_buffer[0].size;
}

/* start_from_buffer(): input deque plane's data into the buffered audio's
 * plane, the deque zeroed. */
void obs_encoder_receive_audio_take_input(struct obs_encoder *encoder, struct audio_data *taken, size_t plane);
void obs_encoder_receive_audio_take_input(struct obs_encoder *encoder, struct audio_data *taken, size_t plane)
{
	taken->data[plane] = encoder->audio_input_buffer[plane].data;
	memset(&encoder->audio_input_buffer[plane], 0, sizeof(struct deque));
}

/* push_back_audio(): size bytes of the plane of data from offset_size. */
void obs_encoder_receive_audio_push_back(struct obs_encoder *encoder, const struct audio_data *data, size_t plane,
					 size_t offset_size, size_t size);
void obs_encoder_receive_audio_push_back(struct obs_encoder *encoder, const struct audio_data *data, size_t plane,
					 size_t offset_size, size_t size)
{
	deque_push_back(&encoder->audio_input_buffer[plane], data->data[plane] + offset_size, size);
}

void obs_encoder_receive_audio_free_taken(struct audio_data *taken, size_t plane);
void obs_encoder_receive_audio_free_taken(struct audio_data *taken, size_t plane)
{
	bfree(taken->data[plane]);
}

size_t obs_encoder_receive_audio_framesize_bytes(const struct obs_encoder *encoder);
size_t obs_encoder_receive_audio_framesize_bytes(const struct obs_encoder *encoder)
{
	return encoder->framesize_bytes;
}

void obs_encoder_receive_audio_frame_zero(struct encoder_frame *enc_frame);
void obs_encoder_receive_audio_frame_zero(struct encoder_frame *enc_frame)
{
	memset(enc_frame, 0, sizeof(struct encoder_frame));
}

void obs_encoder_receive_audio_pop_front(struct obs_encoder *encoder, size_t plane);
void obs_encoder_receive_audio_pop_front(struct obs_encoder *encoder, size_t plane)
{
	deque_pop_front(&encoder->audio_input_buffer[plane], encoder->audio_output_buffer[plane],
			encoder->framesize_bytes);
}

void obs_encoder_receive_audio_frame_plane(struct encoder_frame *enc_frame, const struct obs_encoder *encoder,
					   size_t plane);
void obs_encoder_receive_audio_frame_plane(struct encoder_frame *enc_frame, const struct obs_encoder *encoder,
					   size_t plane)
{
	enc_frame->data[plane] = encoder->audio_output_buffer[plane];
	enc_frame->linesize[plane] = (uint32_t)encoder->framesize_bytes;
}

size_t obs_encoder_receive_audio_framesize(const struct obs_encoder *encoder);
size_t obs_encoder_receive_audio_framesize(const struct obs_encoder *encoder)
{
	return encoder->framesize;
}

int64_t obs_encoder_receive_audio_cur_pts(const struct obs_encoder *encoder);
int64_t obs_encoder_receive_audio_cur_pts(const struct obs_encoder *encoder)
{
	return encoder->cur_pts;
}

void obs_encoder_receive_audio_frame_set(struct encoder_frame *enc_frame, uint32_t frames, int64_t pts);
void obs_encoder_receive_audio_frame_set(struct encoder_frame *enc_frame, uint32_t frames, int64_t pts)
{
	enc_frame->frames = frames;
	enc_frame->pts = pts;
}

/* do_encode() of enc_frame with no timestamp. */
bool obs_encoder_receive_audio_encode(struct obs_encoder *encoder, struct encoder_frame *enc_frame);
bool obs_encoder_receive_audio_encode(struct obs_encoder *encoder, struct encoder_frame *enc_frame)
{
	return do_encode(encoder, enc_frame, NULL);
}

void obs_encoder_receive_audio_set_cur_pts(struct obs_encoder *encoder, int64_t pts);
void obs_encoder_receive_audio_set_cur_pts(struct obs_encoder *encoder, int64_t pts)
{
	encoder->cur_pts = pts;
}
