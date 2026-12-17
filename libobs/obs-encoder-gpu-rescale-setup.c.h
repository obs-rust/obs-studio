#include "libobs/build/libobs.pch.h"

/* maybe_set_up_gpu_rescale() and its helper, moved verbatim out of
 * obs-encoder.c.h, kept for the C reference (group
 * libobs.ported-encoder-gpu-rescale-setup), where
 * obs_encoder_set_up_gpu_rescale() in obs-encoder-gpu-rescale-setup-entry.c.h
 * calls it. The hybrid runs the Rust port (obs-encoder::gpu_rescale_setup,
 * #7077) over obs-encoder-gpu-rescale-setup-fields.c.h. */

/**
 * GPU based rescaling is currently implemented via core video mixes,
 * i.e. a core mix with matching width/height/format/colorspace/range
 * will be created if it doesn't exist already to generate encoder
 * input
 */
/* The fields of a video output that obs-encoder-gpu-rescale.c matches on. */
static inline struct obs_encoder_gpu_rescale_output gpu_rescale_output(const struct video_output_info *voi)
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

/* The decisions are obs-encoder-gpu-rescale.c's: the gates, the target
 * output and the match of a mix. The searches, the locks, the mix creation
 * and every store stay here, in their order. */
static void maybe_set_up_gpu_rescale(struct obs_encoder *encoder)
{
	struct obs_core_video_mix *mix, *current_mix;
	bool create_mix = true;
	struct obs_video_info ovi;
	const struct video_output_info *info;

	const struct obs_encoder_gpu_rescale_request request = {
		.scale_type = (int)encoder->gpu_scale_type,
		.scaled_width = encoder->scaled_width,
		.scaled_height = encoder->scaled_height,
		.format = (int)encoder->preferred_format,
		.colorspace = (int)encoder->preferred_space,
		.range = (int)encoder->preferred_range,
	};
	if (!obs_encoder_gpu_rescale_wanted(encoder->media != NULL, &request))
		return;

	info = video_output_get_info(encoder->media);
	const struct obs_encoder_gpu_rescale_output video = gpu_rescale_output(info);
	const struct obs_encoder_gpu_rescale_output target = obs_encoder_gpu_rescale_target(&request, &video);

	current_mix = get_mix_for_video(encoder->media);
	if (!current_mix)
		return;

	/* Store original video_t so it can be restored if scaling is disabled. */
	if (!current_mix->encoder_only_mix)
		encoder->original_video = encoder->media;

	pthread_mutex_lock(&obs->video.mixes_mutex);
	for (size_t i = 0; i < obs->video.mixes.num; i++) {
		struct obs_core_video_mix *current = obs->video.mixes.array[i];
		const struct video_output_info *voi = video_output_get_info(current->video);
		const struct obs_encoder_gpu_rescale_output output = gpu_rescale_output(voi);
		if (!obs_encoder_gpu_rescale_matches(current_mix->view == current->view, (int)current->ovi.scale_type,
						     &output, (int)encoder->gpu_scale_type, &target))
			continue;

		current->encoder_refs += 1;
		obs_encoder_set_video(encoder, current->video);
		create_mix = false;
		break;
	}

	pthread_mutex_unlock(&obs->video.mixes_mutex);

	if (!create_mix)
		return;

	ovi = current_mix->ovi;

	ovi.output_format = (enum video_format)target.format;
	ovi.colorspace = (enum video_colorspace)target.colorspace;
	ovi.range = (enum video_range_type)target.range;

	ovi.output_height = target.height;
	ovi.output_width = target.width;
	ovi.scale_type = encoder->gpu_scale_type;

	ovi.gpu_conversion = true;

	mix = obs_create_video_mix(&ovi);
	if (!mix)
		return;

	mix->encoder_only_mix = true;
	mix->encoder_refs = 1;
	mix->view = current_mix->view;

	pthread_mutex_lock(&obs->video.mixes_mutex);

	// double check that nobody else added a matching mix while we've created our mix
	for (size_t i = 0; i < obs->video.mixes.num; i++) {
		struct obs_core_video_mix *current = obs->video.mixes.array[i];
		const struct video_output_info *voi = video_output_get_info(current->video);
		const struct obs_encoder_gpu_rescale_output output = gpu_rescale_output(voi);
		if (!obs_encoder_gpu_rescale_matches(current->view == current_mix->view, (int)current->ovi.scale_type,
						     &output, (int)encoder->gpu_scale_type, &target))
			continue;

		/* The mix is freed when its last encoder lets go, so this
		 * encoder needs its own reference, as in the first search. */
		current->encoder_refs += 1;
		obs_encoder_set_video(encoder, current->video);
		create_mix = false;
		break;
	}

	if (!create_mix) {
		obs_free_video_mix(mix);
	} else {
		da_push_back(obs->video.mixes, &mix);
		obs_encoder_set_video(encoder, mix->video);
	}

	pthread_mutex_unlock(&obs->video.mixes_mutex);
}
