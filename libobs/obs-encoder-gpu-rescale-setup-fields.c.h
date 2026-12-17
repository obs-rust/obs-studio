#include "libobs/build/libobs.pch.h"

/* The steps of maybe_set_up_gpu_rescale() (#7077), which the Rust
 * obs_encoder_set_up_gpu_rescale() runs in the original's order and decides
 * which run; C keeps the GPU rescale decisions, get_mix_for_video(), the
 * mixes mutex, the mix list, the mix fields, obs_create_video_mix(),
 * obs_free_video_mix() and obs_encoder_set_video(), so no layout is
 * mirrored. Hidden in libobs: not EXPORT. */
void obs_encoder_set_up_gpu_rescale(obs_encoder_t *encoder);

bool obs_encoder_gpu_rescale_setup_wanted(const obs_encoder_t *encoder);
void obs_encoder_gpu_rescale_setup_target(const obs_encoder_t *encoder, struct obs_encoder_gpu_rescale_output *target);
struct obs_core_video_mix *obs_encoder_gpu_rescale_setup_current_mix(const obs_encoder_t *encoder);
bool obs_encoder_gpu_rescale_setup_encoder_only(const struct obs_core_video_mix *mix);
void obs_encoder_gpu_rescale_setup_store_original_video(obs_encoder_t *encoder);
void obs_encoder_gpu_rescale_setup_lock_mixes(void);
size_t obs_encoder_gpu_rescale_setup_mix_count(void);
bool obs_encoder_gpu_rescale_setup_matches(const obs_encoder_t *encoder, size_t idx,
					   const struct obs_core_video_mix *current_mix,
					   const struct obs_encoder_gpu_rescale_output *target);
void obs_encoder_gpu_rescale_setup_use_mix(obs_encoder_t *encoder, size_t idx);
void obs_encoder_gpu_rescale_setup_unlock_mixes(void);
struct obs_core_video_mix *
obs_encoder_gpu_rescale_setup_create_mix(const obs_encoder_t *encoder, const struct obs_core_video_mix *current_mix,
					 const struct obs_encoder_gpu_rescale_output *target);
void obs_encoder_gpu_rescale_setup_claim_mix(struct obs_core_video_mix *mix,
					     const struct obs_core_video_mix *current_mix);
void obs_encoder_gpu_rescale_setup_free_mix(struct obs_core_video_mix *mix);
void obs_encoder_gpu_rescale_setup_add_mix(struct obs_core_video_mix *mix);
void obs_encoder_gpu_rescale_setup_use_new_mix(obs_encoder_t *encoder, const struct obs_core_video_mix *mix);

static inline struct obs_encoder_gpu_rescale_request gpu_rescale_setup_request(const struct obs_encoder *encoder)
{
	const struct obs_encoder_gpu_rescale_request request = {
		.scale_type = (int)encoder->gpu_scale_type,
		.scaled_width = encoder->scaled_width,
		.scaled_height = encoder->scaled_height,
		.format = (int)encoder->preferred_format,
		.colorspace = (int)encoder->preferred_space,
		.range = (int)encoder->preferred_range,
	};
	return request;
}

static inline struct obs_encoder_gpu_rescale_output gpu_rescale_setup_output(const struct video_output_info *voi)
{
	const struct obs_encoder_gpu_rescale_output output = {
		.width = voi->width,
		.height = voi->height,
		.format = (int)voi->format,
		.colorspace = (int)voi->colorspace,
		.range = (int)voi->range,
	};
	return output;
}

bool obs_encoder_gpu_rescale_setup_wanted(const obs_encoder_t *encoder)
{
	const struct obs_encoder_gpu_rescale_request request = gpu_rescale_setup_request(encoder);
	return obs_encoder_gpu_rescale_wanted(encoder->media != NULL, &request);
}

void obs_encoder_gpu_rescale_setup_target(const obs_encoder_t *encoder, struct obs_encoder_gpu_rescale_output *target)
{
	const struct obs_encoder_gpu_rescale_request request = gpu_rescale_setup_request(encoder);
	const struct video_output_info *info = video_output_get_info(encoder->media);
	const struct obs_encoder_gpu_rescale_output video = gpu_rescale_setup_output(info);
	*target = obs_encoder_gpu_rescale_target(&request, &video);
}

struct obs_core_video_mix *obs_encoder_gpu_rescale_setup_current_mix(const obs_encoder_t *encoder)
{
	return get_mix_for_video(encoder->media);
}

bool obs_encoder_gpu_rescale_setup_encoder_only(const struct obs_core_video_mix *mix)
{
	return mix->encoder_only_mix;
}

void obs_encoder_gpu_rescale_setup_store_original_video(obs_encoder_t *encoder)
{
	encoder->original_video = encoder->media;
}

void obs_encoder_gpu_rescale_setup_lock_mixes(void)
{
	pthread_mutex_lock(&obs->video.mixes_mutex);
}

size_t obs_encoder_gpu_rescale_setup_mix_count(void)
{
	return obs->video.mixes.num;
}

bool obs_encoder_gpu_rescale_setup_matches(const obs_encoder_t *encoder, size_t idx,
					   const struct obs_core_video_mix *current_mix,
					   const struct obs_encoder_gpu_rescale_output *target)
{
	const struct obs_core_video_mix *current = obs->video.mixes.array[idx];
	const struct video_output_info *voi = video_output_get_info(current->video);
	const struct obs_encoder_gpu_rescale_output output = gpu_rescale_setup_output(voi);
	return obs_encoder_gpu_rescale_matches(current_mix->view == current->view, (int)current->ovi.scale_type,
					       &output, (int)encoder->gpu_scale_type, target);
}

void obs_encoder_gpu_rescale_setup_use_mix(obs_encoder_t *encoder, size_t idx)
{
	struct obs_core_video_mix *current = obs->video.mixes.array[idx];
	current->encoder_refs += 1;
	obs_encoder_set_video(encoder, current->video);
}

void obs_encoder_gpu_rescale_setup_unlock_mixes(void)
{
	pthread_mutex_unlock(&obs->video.mixes_mutex);
}

struct obs_core_video_mix *obs_encoder_gpu_rescale_setup_create_mix(const obs_encoder_t *encoder,
								    const struct obs_core_video_mix *current_mix,
								    const struct obs_encoder_gpu_rescale_output *target)
{
	struct obs_video_info ovi = current_mix->ovi;

	ovi.output_format = (enum video_format)target->format;
	ovi.colorspace = (enum video_colorspace)target->colorspace;
	ovi.range = (enum video_range_type)target->range;

	ovi.output_height = target->height;
	ovi.output_width = target->width;
	ovi.scale_type = encoder->gpu_scale_type;

	ovi.gpu_conversion = true;

	return obs_create_video_mix(&ovi);
}

void obs_encoder_gpu_rescale_setup_claim_mix(struct obs_core_video_mix *mix,
					     const struct obs_core_video_mix *current_mix)
{
	mix->encoder_only_mix = true;
	mix->encoder_refs = 1;
	mix->view = current_mix->view;
}

void obs_encoder_gpu_rescale_setup_free_mix(struct obs_core_video_mix *mix)
{
	obs_free_video_mix(mix);
}

void obs_encoder_gpu_rescale_setup_add_mix(struct obs_core_video_mix *mix)
{
	da_push_back(obs->video.mixes, &mix);
}

void obs_encoder_gpu_rescale_setup_use_new_mix(obs_encoder_t *encoder, const struct obs_core_video_mix *mix)
{
	obs_encoder_set_video(encoder, mix->video);
}
