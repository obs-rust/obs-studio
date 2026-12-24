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

#include "plugins/obs-outputs/build/obs-outputs.pch.h"

/* The FLV writer's C side: the libobs queries, the allocation and the file
 * I/O. outputs-mux.h turns the values into bytes: Rust in the hybrid build
 * (rust/obs-outputs, #7692), the original C in the C backend. */

static inline double encoder_bitrate(obs_encoder_t *encoder)
{
	obs_data_t *settings = obs_encoder_get_settings(encoder);
	double bitrate = obs_data_get_double(settings, "bitrate");

	obs_data_release(settings);
	return bitrate;
}

/* The rate the encoder gets. video_output_get_frame_rate() answers for the
 * main video, so it ignores the encoder's frame rate divisor. */
static inline double encoder_frame_rate(const obs_encoder_t *encoder)
{
	const struct video_output_info *voi = video_output_get_info(obs_encoder_video(encoder));

	return voi ? (double)voi->fps_num / (double)voi->fps_den : 0.0;
}

static const double VIDEODATA_AVCVIDEOPACKET = 7.0;
// Additional FLV onMetaData values for Enhanced RTMP/FLV
static const double VIDEODATA_AV1VIDEOPACKET = 1635135537.0; // FourCC "av01"
#ifdef ENABLE_HEVC
static const double VIDEODATA_HEVCVIDEOPACKET = 1752589105.0; // FourCC "hvc1"
#endif

static inline double encoder_video_codec(obs_encoder_t *encoder)
{
	const char *codec = obs_encoder_get_codec(encoder);

	if (strcmp(codec, "h264") == 0)
		return VIDEODATA_AVCVIDEOPACKET;
	if (strcmp(codec, "av1") == 0)
		return VIDEODATA_AV1VIDEOPACKET;
#ifdef ENABLE_HEVC
	if (strcmp(codec, "hevc") == 0)
		return VIDEODATA_HEVCVIDEOPACKET;
#endif

	return 0.0;
}

void write_file_info(FILE *file, int64_t duration_ms, int64_t size)
{
	uint8_t buf[64];
	size_t info_size = obs_outputs_flv_file_info(duration_ms, size, buf, sizeof(buf));

	assert(info_size <= sizeof(buf));

	fseek(file, OBS_OUTPUTS_FLV_FILE_INFO_OFFSET, SEEK_SET);
	fwrite(buf, 1, info_size, file);
}

void flv_meta_data(obs_output_t *context, uint8_t **output, size_t *size, bool write_header)
{
	obs_encoder_t *vencoder = obs_output_get_video_encoder(context);
	obs_encoder_t *aencoder = obs_output_get_audio_encoder(context, 0);
	struct dstr encoder_name = {0};

	dstr_printf(&encoder_name, "%s (libobs version ", MODULE_NAME);
	dstr_cat(&encoder_name, obs_get_version_string());
	dstr_cat(&encoder_name, ")");

	const struct obs_outputs_flv_meta meta = {
		.width = (double)obs_encoder_get_width(vencoder),
		.height = (double)obs_encoder_get_height(vencoder),
		.video_codec_id = encoder_video_codec(vencoder),
		.video_bitrate = encoder_bitrate(vencoder),
		.frame_rate = encoder_frame_rate(vencoder),
		.audio_bitrate = encoder_bitrate(aencoder),
		.audio_sample_rate = (double)obs_encoder_get_sample_rate(aencoder),
		.audio_channels = audio_output_get_channels(obs_encoder_audio(aencoder)),
		.encoder = encoder_name.array,
	};

	*size = obs_outputs_flv_meta_data(&meta, write_header, NULL, 0);
	*output = bmalloc(*size);
	obs_outputs_flv_meta_data(&meta, write_header, *output, *size);

	dstr_free(&encoder_name);
}

static struct obs_outputs_flv_packet flv_packet_fields(const struct encoder_packet *packet, int32_t dts_offset)
{
	return (struct obs_outputs_flv_packet){
		.data = packet->data,
		.size = packet->size,
		.pts = packet->pts,
		.dts = packet->dts,
		.timebase_den = packet->timebase_den,
		.dts_offset = dts_offset,
		.video = packet->type == OBS_ENCODER_VIDEO,
		.keyframe = packet->keyframe,
	};
}

/* An empty packet can have no tag; callers still bfree(*output). */
static void flv_packet_output(uint8_t *tag, size_t tag_size, uint8_t **output, size_t *size)
{
	if (!tag_size) {
		bfree(tag);
		tag = NULL;
	}
	*output = tag;
	*size = tag_size;
}

void flv_packet_mux(struct encoder_packet *packet, int32_t dts_offset, uint8_t **output, size_t *size, bool is_header)
{
	const struct obs_outputs_flv_packet fields = flv_packet_fields(packet, dts_offset);
	const size_t capacity = packet->size + OBS_OUTPUTS_FLV_TAG_OVERHEAD;
	uint8_t *tag = bmalloc(capacity);
	size_t tag_size = obs_outputs_flv_tag(&fields, is_header, tag, capacity);

	assert(tag_size <= capacity);
	flv_packet_output(tag, tag_size, output, size);
}

static void flv_packet_mux_ex(const struct encoder_packet *packet, uint32_t codec, int32_t dts_offset, uint8_t **output,
			      size_t *size, uint32_t kind, size_t idx)
{
	const struct obs_outputs_flv_packet fields = flv_packet_fields(packet, dts_offset);
	const size_t capacity = packet->size + OBS_OUTPUTS_FLV_TAG_OVERHEAD;
	uint8_t *tag = bmalloc(capacity);
	size_t tag_size = obs_outputs_flv_tag_ex(&fields, codec, kind, idx, tag, capacity);

	assert(tag_size <= capacity);
	flv_packet_output(tag, tag_size, output, size);
}

static uint32_t flv_video_codec(enum video_id_t codec)
{
	assert(codec != CODEC_NONE);
#ifndef ENABLE_HEVC
	/* never requested without HEVC; the tag then names H.264 */
	assert(codec != CODEC_HEVC);
	if (codec == CODEC_HEVC)
		codec = CODEC_H264;
#endif
	return (uint32_t)codec;
}

// Y2023 spec

void flv_packet_start(struct encoder_packet *packet, enum video_id_t codec, uint8_t **output, size_t *size, size_t idx)
{
	assert(packet->type == OBS_ENCODER_VIDEO);
	flv_packet_mux_ex(packet, flv_video_codec(codec), 0, output, size, OBS_OUTPUTS_FLV_SEQUENCE_START, idx);
}

void flv_packet_frames(struct encoder_packet *packet, enum video_id_t codec, int32_t dts_offset, uint8_t **output,
		       size_t *size, size_t idx)
{
	assert(packet->type == OBS_ENCODER_VIDEO);
	flv_packet_mux_ex(packet, flv_video_codec(codec), dts_offset, output, size, OBS_OUTPUTS_FLV_FRAMES, idx);
}

void flv_packet_end(struct encoder_packet *packet, enum video_id_t codec, uint8_t **output, size_t *size, size_t idx)
{
	assert(packet->type == OBS_ENCODER_VIDEO);
	flv_packet_mux_ex(packet, flv_video_codec(codec), 0, output, size, OBS_OUTPUTS_FLV_SEQUENCE_END, idx);
}

void flv_packet_audio_start(struct encoder_packet *packet, enum audio_id_t codec, uint8_t **output, size_t *size,
			    size_t idx)
{
	assert(packet->type == OBS_ENCODER_AUDIO);
	flv_packet_mux_ex(packet, (uint32_t)codec, 0, output, size, OBS_OUTPUTS_FLV_SEQUENCE_START, idx);
}

void flv_packet_audio_frames(struct encoder_packet *packet, enum audio_id_t codec, int32_t dts_offset, uint8_t **output,
			     size_t *size, size_t idx)
{
	assert(packet->type == OBS_ENCODER_AUDIO);
	flv_packet_mux_ex(packet, (uint32_t)codec, dts_offset, output, size, OBS_OUTPUTS_FLV_FRAMES, idx);
}

void flv_packet_metadata(enum video_id_t codec_id, uint8_t **output, size_t *size, int bits_per_raw_sample,
			 uint8_t color_primaries, int color_trc, int color_space, int min_luminance, int max_luminance,
			 size_t idx)
{
	const uint32_t codec = flv_video_codec(codec_id);
	const struct obs_outputs_flv_color color = {
		.bits_per_raw_sample = bits_per_raw_sample,
		.transfer = color_trc,
		.space = color_space,
		.min_luminance = min_luminance,
		.max_luminance = max_luminance,
		.primaries = color_primaries,
	};

	*size = obs_outputs_flv_color_metadata(codec, &color, idx, NULL, 0);
	*output = bmalloc(*size);
	obs_outputs_flv_color_metadata(codec, &color, idx, *output, *size);
}
