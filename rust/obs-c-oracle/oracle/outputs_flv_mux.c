/* Test-only oracle: the original plugins/obs-outputs/flv-mux.c.h
 * (legacy/obs-outputs-flv-mux.c, #7692) and librtmp's AMF encoders, behind the
 * C ABI of plugins/obs-outputs/outputs-mux.h, so Tier 3 gives both sides the
 * same call. The libobs queries of flv_meta_data() read a fixture. */
#include <assert.h>
#include <stdio.h>
#include <string.h>

/* the oracle copies of the libobs functions it calls */
#define array_output_serializer_init oracle_array_output_serializer_init
#define array_output_serializer_free oracle_array_output_serializer_free
#define dstr_printf oracle_dstr_printf

#include <obs.h>
#include <util/array-serializer.h>
#include <util/dstr.h>

#define NO_CRYPTO
#define ENABLE_HEVC
#include "plugins/obs-outputs/flv-mux.h"
#include "plugins/obs-outputs/obs-output-ver.h"
#include "plugins/obs-outputs/outputs-mux.h"
#include "plugins/obs-outputs/rtmp-helpers.h"
#include "plugins/obs-outputs/librtmp/bytes.h"

/* Vendored K&R C, exempt from our warnings as in its own target. */
#if defined(__GNUC__) || defined(__clang__) /* clang-cl has only the latter */
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wcast-qual"
#pragma GCC diagnostic ignored "-Wconversion"
#pragma GCC diagnostic ignored "-Wmissing-prototypes"
#pragma GCC diagnostic ignored "-Wpedantic"
#pragma GCC diagnostic ignored "-Wshadow"
#pragma GCC diagnostic ignored "-Wsign-conversion"
#pragma GCC diagnostic ignored "-Wunused-variable"
#elif defined(_MSC_VER)
#pragma warning(push)
#pragma warning(disable : 4101 4189 4244 4245 4267 4456 4702 4706)
#endif
#define RTMP_Log(...) ((void)0)
#define RTMP_LogHexString(...) ((void)0)
#include "obs-outputs-amf.inc"
#undef RTMP_Log
#undef RTMP_LogHexString
#if defined(__GNUC__) || defined(__clang__) /* clang-cl has only the latter */
#pragma GCC diagnostic pop
#elif defined(_MSC_VER)
#pragma warning(pop)
#endif

/* What flv_meta_data() asks libobs for. Not thread local: the one Rust caller
 * holds a lock. */
static struct {
	const struct obs_outputs_flv_meta *meta;
	const char *codec;
	struct video_output_info info;
} flv_fixture;

/* The encoders are told apart by address only. */
static char flv_vencoder;
static char flv_aencoder;

#define obs_output_get_video_encoder(output) ((void)(output), (obs_encoder_t *)&flv_vencoder)
#define obs_output_get_audio_encoder(output, idx) ((void)(output), (void)(idx), (obs_encoder_t *)&flv_aencoder)
#define obs_encoder_audio(encoder) ((void)(encoder), (audio_t *)NULL)
#define obs_encoder_video(encoder) ((void)(encoder), (video_t *)NULL)
#define obs_encoder_get_settings(encoder) ((obs_data_t *)(encoder))
#define obs_data_get_double(settings, name)                                                          \
	((void)(name), (const void *)(settings) == &flv_vencoder ? flv_fixture.meta->video_bitrate \
								 : flv_fixture.meta->audio_bitrate)
#define obs_data_release(settings) ((void)(settings))
#define obs_encoder_get_codec(encoder) ((void)(encoder), flv_fixture.codec)
#define obs_encoder_get_width(encoder) ((void)(encoder), (uint32_t)flv_fixture.meta->width)
#define obs_encoder_get_height(encoder) ((void)(encoder), (uint32_t)flv_fixture.meta->height)
#define obs_encoder_get_sample_rate(encoder) ((void)(encoder), (uint32_t)flv_fixture.meta->audio_sample_rate)
#define video_output_get_info(video) ((void)(video), &flv_fixture.info)
#define audio_output_get_channels(audio) ((void)(audio), flv_fixture.meta->audio_channels)
/* meta->encoder is the version here, not the whole string */
#define obs_get_version_string() (flv_fixture.meta->encoder)

#define write_file_info oracle_write_file_info
#define flv_meta_data oracle_flv_meta_data
#define flv_packet_mux oracle_flv_packet_mux
#define flv_packet_ex oracle_flv_packet_ex
#define flv_packet_audio_ex oracle_flv_packet_audio_ex
#define flv_packet_start oracle_flv_packet_start
#define flv_packet_frames oracle_flv_packet_frames
#define flv_packet_end oracle_flv_packet_end
#define flv_packet_metadata oracle_flv_packet_metadata
#define flv_packet_audio_start oracle_flv_packet_audio_start
#define flv_packet_audio_frames oracle_flv_packet_audio_frames
#define AUDIO_HEADER_EX oracle_AUDIO_HEADER_EX
#define FRAME_HEADER_EX oracle_FRAME_HEADER_EX

/* the names flv-mux.h declared before the renames */
extern void write_file_info(FILE *file, int64_t duration_ms, int64_t size);
extern void flv_meta_data(obs_output_t *context, uint8_t **output, size_t *size, bool write_header);
extern void flv_packet_mux(struct encoder_packet *packet, int32_t dts_offset, uint8_t **output, size_t *size,
			   bool is_header);
extern void flv_packet_start(struct encoder_packet *packet, enum video_id_t codec, uint8_t **output, size_t *size,
			     size_t idx);
extern void flv_packet_frames(struct encoder_packet *packet, enum video_id_t codec, int32_t dts_offset,
			      uint8_t **output, size_t *size, size_t idx);
extern void flv_packet_end(struct encoder_packet *packet, enum video_id_t codec, uint8_t **output, size_t *size,
			   size_t idx);
extern void flv_packet_metadata(enum video_id_t codec, uint8_t **output, size_t *size, int bits_per_raw_sample,
				uint8_t color_primaries, int color_trc, int color_space, int min_luminance,
				int max_luminance, size_t idx);
extern void flv_packet_audio_start(struct encoder_packet *packet, enum audio_id_t codec, uint8_t **output, size_t *size,
				   size_t idx);
extern void flv_packet_audio_frames(struct encoder_packet *packet, enum audio_id_t codec, int32_t dts_offset,
				    uint8_t **output, size_t *size, size_t idx);
extern const uint8_t AUDIO_HEADER_EX;
extern const uint8_t FRAME_HEADER_EX;

#include "obs-outputs-flv-mux.inc"

/* Hand the original's buffer over as outputs-mux.h does. */
static size_t flv_give(uint8_t *data, size_t size, uint8_t *out, size_t capacity)
{
	if (size && size <= capacity)
		memcpy(out, data, size);
	bfree(data);
	return size;
}

static struct encoder_packet flv_take(const struct obs_outputs_flv_packet *packet)
{
	struct encoder_packet original = {0};
	original.data = (uint8_t *)(uintptr_t)packet->data;
	original.size = packet->size;
	original.pts = packet->pts;
	original.dts = packet->dts;
	original.timebase_num = 1;
	original.timebase_den = packet->timebase_den;
	original.type = packet->video ? OBS_ENCODER_VIDEO : OBS_ENCODER_AUDIO;
	original.keyframe = packet->keyframe;
	return original;
}

/* Test-only exports called from Rust over FFI. */
size_t oracle_outputs_flv_tag(const struct obs_outputs_flv_packet *packet, bool is_header, uint8_t *out,
			      size_t capacity);
size_t oracle_outputs_flv_tag_ex(const struct obs_outputs_flv_packet *packet, uint32_t codec, uint32_t kind,
				 size_t track, uint8_t *out, size_t capacity);
size_t oracle_outputs_flv_color_metadata(uint32_t codec, const struct obs_outputs_flv_color *color, size_t track,
					 uint8_t *out, size_t capacity);
size_t oracle_outputs_flv_meta_data(const struct obs_outputs_flv_meta *meta, const char *codec, uint32_t fps_num,
				    uint32_t fps_den, bool write_header, uint8_t *out, size_t capacity);
bool oracle_outputs_flv_file_info(const char *path, int64_t duration_ms, int64_t size);
size_t oracle_outputs_flv_layout(size_t index);

size_t oracle_outputs_flv_tag(const struct obs_outputs_flv_packet *packet, bool is_header, uint8_t *out,
			      size_t capacity)
{
	struct encoder_packet original = flv_take(packet);
	uint8_t *data;
	size_t size;
	flv_packet_mux(&original, packet->dts_offset, &data, &size, is_header);
	return flv_give(data, size, out, capacity);
}

/* A sequence start or end has no offset in the original's API: the caller
 * passes 0. */
size_t oracle_outputs_flv_tag_ex(const struct obs_outputs_flv_packet *packet, uint32_t codec, uint32_t kind,
				 size_t track, uint8_t *out, size_t capacity)
{
	struct encoder_packet original = flv_take(packet);
	uint8_t *data;
	size_t size;
	assert(kind == OBS_OUTPUTS_FLV_FRAMES || packet->dts_offset == 0);
	if (packet->video) {
		enum video_id_t video = (enum video_id_t)codec;
		if (kind == OBS_OUTPUTS_FLV_SEQUENCE_START)
			flv_packet_start(&original, video, &data, &size, track);
		else if (kind == OBS_OUTPUTS_FLV_FRAMES)
			flv_packet_frames(&original, video, packet->dts_offset, &data, &size, track);
		else
			flv_packet_end(&original, video, &data, &size, track);
	} else {
		enum audio_id_t audio = (enum audio_id_t)codec;
		if (kind == OBS_OUTPUTS_FLV_SEQUENCE_START)
			flv_packet_audio_start(&original, audio, &data, &size, track);
		else
			flv_packet_audio_frames(&original, audio, packet->dts_offset, &data, &size, track);
	}
	return flv_give(data, size, out, capacity);
}

size_t oracle_outputs_flv_color_metadata(uint32_t codec, const struct obs_outputs_flv_color *color, size_t track,
					 uint8_t *out, size_t capacity)
{
	uint8_t *data;
	size_t size;
	flv_packet_metadata((enum video_id_t)codec, &data, &size, color->bits_per_raw_sample, color->primaries,
			    color->transfer, color->space, color->min_luminance, color->max_luminance, track);
	return flv_give(data, size, out, capacity);
}

/* `meta` with the values the original computes left out: the codec is a name,
 * the frame rate a fraction, and `encoder` only the version. */
size_t oracle_outputs_flv_meta_data(const struct obs_outputs_flv_meta *meta, const char *codec, uint32_t fps_num,
				    uint32_t fps_den, bool write_header, uint8_t *out, size_t capacity)
{
	uint8_t *data;
	size_t size;
	flv_fixture.meta = meta;
	flv_fixture.codec = codec;
	flv_fixture.info.fps_num = fps_num;
	flv_fixture.info.fps_den = fps_den;
	flv_meta_data(NULL, &data, &size, write_header);
	return flv_give(data, size, out, capacity);
}

/* The original patches a file, so this patches the one at `path`. */
bool oracle_outputs_flv_file_info(const char *path, int64_t duration_ms, int64_t size)
{
	/* flv-mux.h defines these in every file that includes it */
	(void)to_audio_type;
	(void)to_video_type;

	FILE *file = fopen(path, "rb+");
	if (!file)
		return false;
	write_file_info(file, duration_ms, size);
	return fclose(file) == 0;
}

/* The structs of outputs-mux.h as the C compiler lays them out: size,
 * alignment, then every offset, in order; SIZE_MAX after the last. */
size_t oracle_outputs_flv_layout(size_t index)
{
	const size_t layout[] = {
		sizeof(struct obs_outputs_flv_packet),
		_Alignof(struct obs_outputs_flv_packet),
		offsetof(struct obs_outputs_flv_packet, data),
		offsetof(struct obs_outputs_flv_packet, size),
		offsetof(struct obs_outputs_flv_packet, pts),
		offsetof(struct obs_outputs_flv_packet, dts),
		offsetof(struct obs_outputs_flv_packet, timebase_den),
		offsetof(struct obs_outputs_flv_packet, dts_offset),
		offsetof(struct obs_outputs_flv_packet, video),
		offsetof(struct obs_outputs_flv_packet, keyframe),
		sizeof(struct obs_outputs_flv_color),
		_Alignof(struct obs_outputs_flv_color),
		offsetof(struct obs_outputs_flv_color, bits_per_raw_sample),
		offsetof(struct obs_outputs_flv_color, transfer),
		offsetof(struct obs_outputs_flv_color, space),
		offsetof(struct obs_outputs_flv_color, min_luminance),
		offsetof(struct obs_outputs_flv_color, max_luminance),
		offsetof(struct obs_outputs_flv_color, primaries),
		sizeof(struct obs_outputs_flv_meta),
		_Alignof(struct obs_outputs_flv_meta),
		offsetof(struct obs_outputs_flv_meta, width),
		offsetof(struct obs_outputs_flv_meta, height),
		offsetof(struct obs_outputs_flv_meta, video_codec_id),
		offsetof(struct obs_outputs_flv_meta, video_bitrate),
		offsetof(struct obs_outputs_flv_meta, frame_rate),
		offsetof(struct obs_outputs_flv_meta, audio_bitrate),
		offsetof(struct obs_outputs_flv_meta, audio_sample_rate),
		offsetof(struct obs_outputs_flv_meta, audio_channels),
		offsetof(struct obs_outputs_flv_meta, encoder),
	};
	return index < sizeof(layout) / sizeof(layout[0]) ? layout[index] : SIZE_MAX;
}
