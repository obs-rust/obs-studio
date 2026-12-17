/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs.pch.h"

#define encoder_active(encoder) os_atomic_load_bool(&encoder->active)
#define set_encoder_active(encoder, val) os_atomic_set_bool(&encoder->active, val)

void encoder_set_video(obs_encoder_t *encoder, video_t *video);

/* Not static: the C reference's remove_connection() (#6296), in its own
 * group, disconnects them by address. Hidden in libobs: not EXPORT. */
void receive_video(void *param, struct video_data *frame);
void receive_audio(void *param, size_t mix_idx, struct audio_data *data);

/* The constants obs-encoder-size.h copies. */
_Static_assert(OBS_ENCODER_SIZE_TYPE_AUDIO == OBS_ENCODER_AUDIO, "OBS_ENCODER_AUDIO");
_Static_assert(OBS_ENCODER_SIZE_TYPE_VIDEO == OBS_ENCODER_VIDEO, "OBS_ENCODER_VIDEO");
_Static_assert(OBS_ENCODER_SIZE_CAP_SCALING == OBS_ENCODER_CAP_SCALING, "OBS_ENCODER_CAP_SCALING");
_Static_assert(OBS_ENCODER_SIZE_AUDIO_FORMAT_UNKNOWN == AUDIO_FORMAT_UNKNOWN, "AUDIO_FORMAT_UNKNOWN");
_Static_assert(OBS_ENCODER_SIZE_SPEAKERS_UNKNOWN == SPEAKERS_UNKNOWN, "SPEAKERS_UNKNOWN");

/* The constants obs-encoder-gpu-rescale.h copies. */
_Static_assert(OBS_ENCODER_GPU_RESCALE_SCALE_DISABLE == OBS_SCALE_DISABLE, "OBS_SCALE_DISABLE");
_Static_assert(OBS_ENCODER_GPU_RESCALE_FORMAT_NONE == VIDEO_FORMAT_NONE, "VIDEO_FORMAT_NONE");
_Static_assert(OBS_ENCODER_GPU_RESCALE_CS_DEFAULT == VIDEO_CS_DEFAULT, "VIDEO_CS_DEFAULT");
_Static_assert(OBS_ENCODER_GPU_RESCALE_RANGE_DEFAULT == VIDEO_RANGE_DEFAULT, "VIDEO_RANGE_DEFAULT");

/* The constant obs-encoder-audio-start.h copies. */
_Static_assert(OBS_ENCODER_AUDIO_START_TYPE_VIDEO == OBS_ENCODER_VIDEO, "OBS_ENCODER_VIDEO");

/* The constant obs-encoder-bind.h copies. */
_Static_assert(OBS_ENCODER_BIND_TYPE_AUDIO == OBS_ENCODER_AUDIO, "OBS_ENCODER_AUDIO");

/* The constants obs-encoder-lifecycle.h copies. */
_Static_assert(OBS_ENCODER_LIFECYCLE_CAP_PASS_TEXTURE == OBS_ENCODER_CAP_PASS_TEXTURE, "OBS_ENCODER_CAP_PASS_TEXTURE");
_Static_assert(OBS_ENCODER_LIFECYCLE_NOT_FOUND == DARRAY_INVALID, "DARRAY_INVALID");

/* The constant obs-encoder-packet-ts.h copies. */
_Static_assert(OBS_ENCODER_PACKET_TS_NOT_FOUND == DARRAY_INVALID, "DARRAY_INVALID");

static inline void get_audio_info(const struct obs_encoder *encoder, struct audio_convert_info *info)
{
	const struct audio_output_info *aoi;
	aoi = audio_output_get_info(encoder->media);

	const struct obs_encoder_audio_fill in = {
		.format = (int)info->format,
		.samples_per_sec = info->samples_per_sec,
		.speakers = (int)info->speakers,
	};
	const struct obs_encoder_audio_fill mix = {
		.format = (int)aoi->format,
		.samples_per_sec = aoi->samples_per_sec,
		.speakers = (int)aoi->speakers,
	};
	const struct obs_encoder_audio_fill out = obs_encoder_size_audio_defaults(&in, &mix);
	info->format = (enum audio_format)out.format;
	info->samples_per_sec = out.samples_per_sec;
	info->speakers = (enum speaker_layout)out.speakers;

	if (encoder->info.get_audio_info)
		encoder->info.get_audio_info(encoder->context.data, info);
}

static inline void get_video_info(struct obs_encoder *encoder, struct video_scale_info *info)
{
	const struct video_output_info *voi;
	voi = video_output_get_info(encoder->media);

	info->format = voi->format;
	info->colorspace = voi->colorspace;
	info->range = voi->range;
	info->width = obs_encoder_get_width(encoder);
	info->height = obs_encoder_get_height(encoder);

	if (encoder->info.get_video_info)
		encoder->info.get_video_info(encoder->context.data, info);

	const struct obs_encoder_size size =
		obs_encoder_size_cap_override(encoder->info.caps, info->width, info->height, voi->width, voi->height);
	info->width = size.width;
	info->height = size.height;
}

static inline bool gpu_encode_available(const struct obs_encoder *encoder)
{
	struct obs_core_video_mix *video = get_mix_for_video(encoder->media);
	if (!video)
		return false;
	return obs_encoder_lifecycle_pass_texture(encoder->info.caps) &&
	       (video->using_p010_tex || video->using_nv12_tex);
}

/* The reconfigure fields of the group and the encoder, copied in and out
 * around the obs-encoder-group-reconfig.h calls under the group mutex. */
/* Private seams shared with the extracted update operation. */
struct obs_encoder_group_reconfig group_reconfig_get(const struct obs_encoder_group *group);
void group_reconfig_set(struct obs_encoder_group *group, const struct obs_encoder_group_reconfig *reconfig);

struct obs_encoder_group_reconfig group_reconfig_get(const struct obs_encoder_group *group)
{
	struct obs_encoder_group_reconfig reconfig;

	reconfig.reconfigure_request = group->reconfigure_request;
	reconfig.next_pts = group->next_pts;
	reconfig.encoders_updated_next_pts = group->encoders_updated_next_pts;
	reconfig.encoders_reconfigured = group->encoders_reconfigured;
	reconfig.reconfigure_again = group->reconfigure_again;
	return reconfig;
}

void group_reconfig_set(struct obs_encoder_group *group, const struct obs_encoder_group_reconfig *reconfig)
{
	group->reconfigure_request = reconfig->reconfigure_request;
	group->next_pts = reconfig->next_pts;
	group->encoders_updated_next_pts = reconfig->encoders_updated_next_pts;
	group->encoders_reconfigured = reconfig->encoders_reconfigured;
	group->reconfigure_again = reconfig->reconfigure_again;
}

struct obs_encoder_interleave_info obs_encoder_interleave_info(const obs_encoder_t *encoder)
{
	struct obs_encoder_interleave_info info = {
		.timebase_num = encoder->timebase_num,
		.timebase_den = encoder->timebase_den,
		.framesize = encoder->framesize,
		.group = encoder->encoder_group,
	};

	return info;
}

static inline size_t get_callback_idx(const struct obs_encoder *encoder, encoded_callback_t new_packet, void *param)
{
	for (size_t i = 0; i < encoder->callbacks.num; i++) {
		struct encoder_callback *cb = encoder->callbacks.array + i;

		if (cb->new_packet == new_packet && cb->param == param)
			return i;
	}

	return DARRAY_INVALID;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef encoder_active
#undef set_encoder_active
