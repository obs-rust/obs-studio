#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust pair_encoders() and calculate_batch_size()
 * (#6713), the two helpers obs_output_begin_data_capture() runs before it
 * hooks the encoders: the output's encoder slots, the first video encoder
 * index, each encoder's init_mutex, active flag, paired_encoders count and
 * the push of a weak reference onto it, the video info, each encoder's frame
 * rate divisor, sample rate and frame size, the interleaver batch size store
 * and its debug log line. Rust decides which are used and in which order.
 * Hidden in libobs: not EXPORT.
 *
 * Both helpers are static in obs-output.c.h's unity group, where
 * obs-output-begin-data-capture-fields.c.h calls them: the inline forwarders
 * below keep those names for it, on the hybrid's Rust bodies or the C
 * reference's originals (libobs.ported-output-begin-helpers). */

/* Defined by obs-output.c.h in the same core-output unity group. */
static bool get_first_video_encoder_index(const struct obs_output *output, size_t *index);

void obs_output_begin_helpers_pair(obs_output_t *output);
void obs_output_begin_helpers_batch_size(obs_output_t *output);

static inline void pair_encoders(obs_output_t *output)
{
	obs_output_begin_helpers_pair(output);
}

static inline void calculate_batch_size(struct obs_output *output)
{
	obs_output_begin_helpers_batch_size(output);
}

struct obs_encoder *obs_output_begin_helpers_video_encoder(const obs_output_t *output, size_t slot);
struct obs_encoder *obs_output_begin_helpers_video_encoder(const obs_output_t *output, size_t slot)
{
	return output->video_encoders[slot];
}

struct obs_encoder *obs_output_begin_helpers_audio_encoder(const obs_output_t *output, size_t slot);
struct obs_encoder *obs_output_begin_helpers_audio_encoder(const obs_output_t *output, size_t slot)
{
	return output->audio_encoders[slot];
}

bool obs_output_begin_helpers_first_video_encoder_index(const obs_output_t *output, size_t *index);
bool obs_output_begin_helpers_first_video_encoder_index(const obs_output_t *output, size_t *index)
{
	return get_first_video_encoder_index(output, index);
}

void obs_output_begin_helpers_lock(struct obs_encoder *encoder);
void obs_output_begin_helpers_lock(struct obs_encoder *encoder)
{
	pthread_mutex_lock(&encoder->init_mutex);
}

void obs_output_begin_helpers_unlock(struct obs_encoder *encoder);
void obs_output_begin_helpers_unlock(struct obs_encoder *encoder)
{
	pthread_mutex_unlock(&encoder->init_mutex);
}

bool obs_output_begin_helpers_active(const struct obs_encoder *encoder);
bool obs_output_begin_helpers_active(const struct obs_encoder *encoder)
{
	return encoder->active;
}

size_t obs_output_begin_helpers_paired_count(const struct obs_encoder *encoder);
size_t obs_output_begin_helpers_paired_count(const struct obs_encoder *encoder)
{
	return encoder->paired_encoders.num;
}

obs_weak_encoder_t *obs_output_begin_helpers_weak(struct obs_encoder *encoder);
obs_weak_encoder_t *obs_output_begin_helpers_weak(struct obs_encoder *encoder)
{
	return obs_encoder_get_weak_encoder(encoder);
}

void obs_output_begin_helpers_push_paired(struct obs_encoder *encoder, obs_weak_encoder_t *weak);
void obs_output_begin_helpers_push_paired(struct obs_encoder *encoder, obs_weak_encoder_t *weak)
{
	da_push_back(encoder->paired_encoders, &weak);
}

void obs_output_begin_helpers_set_batch_size(obs_output_t *output, size_t size);
void obs_output_begin_helpers_set_batch_size(obs_output_t *output, size_t size)
{
	output->interleaver_max_batch_size = size;
}

/* obs_get_video_info(); with no video the C reads an uninitialized
 * struct, here the frame rate reads 0/0. */
void obs_output_begin_helpers_video_info(uint32_t *fps_num, uint32_t *fps_den);
void obs_output_begin_helpers_video_info(uint32_t *fps_num, uint32_t *fps_den)
{
	struct obs_video_info ovi;
	memset(&ovi, 0, sizeof(ovi));
	obs_get_video_info(&ovi);
	*fps_num = ovi.fps_num;
	*fps_den = ovi.fps_den;
}

uint32_t obs_output_begin_helpers_frame_rate_divisor(const struct obs_encoder *encoder);
uint32_t obs_output_begin_helpers_frame_rate_divisor(const struct obs_encoder *encoder)
{
	return obs_encoder_get_frame_rate_divisor(encoder);
}

uint32_t obs_output_begin_helpers_sample_rate(const struct obs_encoder *encoder);
uint32_t obs_output_begin_helpers_sample_rate(const struct obs_encoder *encoder)
{
	return obs_encoder_get_sample_rate(encoder);
}

size_t obs_output_begin_helpers_frame_size(const struct obs_encoder *encoder);
size_t obs_output_begin_helpers_frame_size(const struct obs_encoder *encoder)
{
	return obs_encoder_get_frame_size(encoder);
}

void obs_output_begin_helpers_log_batch_size(const obs_output_t *output);
void obs_output_begin_helpers_log_batch_size(const obs_output_t *output)
{
	blog(LOG_DEBUG, "Maximum interleaver batch size for '%s' calculated to be %zu packets",
	     obs_output_get_name(output), output->interleaver_max_batch_size);
}
