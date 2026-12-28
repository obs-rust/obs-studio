/* The FFmpeg that shared/media-playback's decoder sees in the oracle: the
 * types of ffmpeg-shim/ffmpeg_shim.h plus the ones only it uses. Its first
 * includer renames every function to oracle_decode_*, because the media-remux
 * stand-in defines some of the same names. oracle/media_decode_ffmpeg.c has
 * the implementation. Names and types follow FFmpeg 8; only the fields that
 * the decoder touches exist. */
#pragma once

#define av_packet_unref oracle_decode_av_packet_unref
#define av_strerror oracle_decode_av_strerror
#define av_rescale_rnd oracle_decode_av_rescale_rnd
#define av_rescale_q oracle_decode_av_rescale_q
#define av_rescale_q_rnd oracle_decode_av_rescale_q_rnd
#define av_packet_alloc oracle_decode_av_packet_alloc
#define av_packet_free oracle_decode_av_packet_free
#define av_packet_ref oracle_decode_av_packet_ref
#define av_frame_alloc oracle_decode_av_frame_alloc
#define av_frame_free oracle_decode_av_frame_free
#define av_frame_unref oracle_decode_av_frame_unref
#define av_frame_copy_props oracle_decode_av_frame_copy_props
#define av_free oracle_decode_av_free
#define av_buffer_ref oracle_decode_av_buffer_ref
#define av_buffer_unref oracle_decode_av_buffer_unref
#define av_hwdevice_ctx_create oracle_decode_av_hwdevice_ctx_create
#define av_hwframe_transfer_data oracle_decode_av_hwframe_transfer_data
#define av_find_best_stream oracle_decode_av_find_best_stream
#define av_dict_get oracle_decode_av_dict_get
#define av_get_media_type_string oracle_decode_av_get_media_type_string
#define avcodec_get_hw_config oracle_decode_avcodec_get_hw_config
#define avcodec_alloc_context3 oracle_decode_avcodec_alloc_context3
#define avcodec_free_context oracle_decode_avcodec_free_context
#define avcodec_parameters_to_context oracle_decode_avcodec_parameters_to_context
#define avcodec_open2 oracle_decode_avcodec_open2
#define avcodec_find_decoder oracle_decode_avcodec_find_decoder
#define avcodec_find_decoder_by_name oracle_decode_avcodec_find_decoder_by_name
#define avcodec_flush_buffers oracle_decode_avcodec_flush_buffers
#define avcodec_send_packet oracle_decode_avcodec_send_packet
#define avcodec_receive_frame oracle_decode_avcodec_receive_frame
#define blog oracle_decode_blog

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include <libavformat/avformat.h>

#define AV_CODEC_FLAG_COPY_OPAQUE (1 << 7)
#define AV_CODEC_FLAG_LOW_DELAY (1 << 19)
#define AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX 0x01
#define AV_DICT_IGNORE_SUFFIX 2
#define AV_FRAME_FLAG_KEY (1 << 1)
#define AV_PKT_FLAG_KEY 0x0001
#define FF_THREAD_SLICE 2

enum AVHWDeviceType {
	AV_HWDEVICE_TYPE_NONE,
	AV_HWDEVICE_TYPE_VDPAU,
	AV_HWDEVICE_TYPE_CUDA,
	AV_HWDEVICE_TYPE_VAAPI,
	AV_HWDEVICE_TYPE_DXVA2,
	AV_HWDEVICE_TYPE_QSV,
	AV_HWDEVICE_TYPE_VIDEOTOOLBOX,
	AV_HWDEVICE_TYPE_D3D11VA,
	AV_HWDEVICE_TYPE_DRM,
};

enum AVPacketSideDataType {
	AV_PKT_DATA_NEW_EXTRADATA = 1,
	AV_PKT_DATA_MASTERING_DISPLAY_METADATA = 20,
	AV_PKT_DATA_CONTENT_LIGHT_LEVEL = 22,
};

typedef struct AVPacketSideData {
	uint8_t *data;
	size_t size;
	enum AVPacketSideDataType type;
} AVPacketSideData;

typedef struct AVMasteringDisplayMetadata {
	AVRational max_luminance;
	int has_luminance;
} AVMasteringDisplayMetadata;

typedef struct AVContentLightMetadata {
	unsigned MaxCLL;
	unsigned MaxFALL;
} AVContentLightMetadata;

typedef struct AVDictionaryEntry {
	char *key;
	char *value;
} AVDictionaryEntry;

typedef struct AVBufferRef AVBufferRef;

typedef struct AVCodec {
	const char *name;
	const char *wrapper_name;
	enum AVCodecID id;
} AVCodec;

typedef struct AVCodecHWConfig {
	enum AVPixelFormat pix_fmt;
	int methods;
	enum AVHWDeviceType device_type;
} AVCodecHWConfig;

typedef struct AVCodecContext {
	const AVCodec *codec;
	enum AVCodecID codec_id;
	void *opaque;
	int flags;
	AVRational pkt_timebase;
	AVRational time_base;
	int thread_count;
	int thread_type;
	AVBufferRef *hw_device_ctx;
} AVCodecContext;

typedef struct AVFrame {
	AVBufferRef *buf;
	int format;
	int flags;
	void *opaque;
	int64_t best_effort_timestamp;
	int64_t duration;
	int nb_samples;
	int sample_rate;
} AVFrame;

AVPacket *av_packet_alloc(void);
void av_packet_free(AVPacket **pkt);
int av_packet_ref(AVPacket *dst, const AVPacket *src);
AVFrame *av_frame_alloc(void);
void av_frame_free(AVFrame **frame);
void av_frame_unref(AVFrame *frame);
int av_frame_copy_props(AVFrame *dst, const AVFrame *src);
void av_free(void *ptr);
AVBufferRef *av_buffer_ref(const AVBufferRef *buf);
void av_buffer_unref(AVBufferRef **buf);
int av_hwdevice_ctx_create(AVBufferRef **device_ctx, enum AVHWDeviceType type, const char *device, AVDictionary *opts,
			   int flags);
int av_hwframe_transfer_data(AVFrame *dst, const AVFrame *src, int flags);
int av_find_best_stream(AVFormatContext *ic, enum AVMediaType type, int wanted_stream_nb, int related_stream,
			const AVCodec **decoder_ret, int flags);
AVDictionaryEntry *av_dict_get(const AVDictionary *m, const char *key, const AVDictionaryEntry *prev, int flags);
const char *av_get_media_type_string(enum AVMediaType media_type);
const AVCodecHWConfig *avcodec_get_hw_config(const AVCodec *codec, int index);
AVCodecContext *avcodec_alloc_context3(const AVCodec *codec);
void avcodec_free_context(AVCodecContext **avctx);
int avcodec_parameters_to_context(AVCodecContext *codec, const AVCodecParameters *par);
int avcodec_open2(AVCodecContext *avctx, const AVCodec *codec, AVDictionary **options);
const AVCodec *avcodec_find_decoder(enum AVCodecID id);
const AVCodec *avcodec_find_decoder_by_name(const char *name);
void avcodec_flush_buffers(AVCodecContext *avctx);
int avcodec_send_packet(AVCodecContext *avctx, const AVPacket *avpkt);
int avcodec_receive_frame(AVCodecContext *avctx, AVFrame *frame);

static inline double av_q2d(AVRational a)
{
	return a.num / (double)a.den;
}

/* The unit's own headers, over the types above. */
#include "shared/media-playback/media-playback/decode.h"
#include "shared/media-playback/media-playback/media-playback.h"
#include "shared/media-playback/media-playback/media.h"
