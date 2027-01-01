#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust receive_audio() (#6696), the raw-audio
 * callback of an audio encoder: the receive_audio and buffer_audio profiler
 * scopes, the call's copy of the packet (its timestamp and frames, and the
 * pause check on it), the encoder's planes, samplerate, blocksize, framesize
 * and framesize_bytes, the strong reference to a paired encoder, the encode
 * frame and do_encode() with no timestamp. Rust decides which are used and in
 * which order, and computes the start alignment, the sizes and the pts step.
 * The pairing and start times, and the audio buffers and pts, have their own
 * owners (obs-encoder-timing-fields.c.h, obs-encoder-frames-fields.c.h, #7706).
 * Hidden in libobs: not EXPORT. */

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

size_t obs_encoder_receive_audio_planes(const struct obs_encoder *encoder);
size_t obs_encoder_receive_audio_planes(const struct obs_encoder *encoder)
{
	return encoder->planes;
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

/* A strong reference to a paired encoder, or NULL when it is gone. */
obs_encoder_t *obs_encoder_receive_audio_paired_get(obs_weak_encoder_t *paired);
obs_encoder_t *obs_encoder_receive_audio_paired_get(obs_weak_encoder_t *paired)
{
	return obs_weak_encoder_get_encoder(paired);
}

/* obs_encoder_release() of the one held, NULL when none. */
void obs_encoder_receive_audio_paired_release(struct obs_encoder *paired);
void obs_encoder_receive_audio_paired_release(struct obs_encoder *paired)
{
	obs_encoder_release(paired);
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

size_t obs_encoder_receive_audio_framesize(const struct obs_encoder *encoder);
size_t obs_encoder_receive_audio_framesize(const struct obs_encoder *encoder)
{
	return encoder->framesize;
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
