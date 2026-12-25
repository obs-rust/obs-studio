/*
 * Copyright (c) 2023 Lain Bailey <lain@obsproject.com>
 *
 * Permission to use, copy, modify, and distribute this software for any
 * purpose with or without fee is hereby granted, provided that the above
 * copyright notice and this permission notice appear in all copies.
 *
 * THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
 * WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
 * MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
 * ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
 * WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
 * ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
 * OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
 */

#include "build/media-playback.pch.h"

/* Private adapter for the Rust port of decode.c.h (rust/obs-media-playback,
 * #7691), not an API. Each function is one FFmpeg call of the original, or a
 * few fields it reads or writes, so the FFmpeg and mp_media layouts stay in C
 * and the Rust decoder decides the calls. The constants and structs below are
 * mirrored in rust/obs-media-playback/src/decode.rs. */

enum {
	OBS_MEDIA_DECODE_CODEC_OTHER = 0,
	OBS_MEDIA_DECODE_CODEC_VP8 = 1,
	OBS_MEDIA_DECODE_CODEC_VP9 = 2,
	/* keeps FFmpeg's default of one thread */
	OBS_MEDIA_DECODE_CODEC_ONE_THREAD = 3,
};

/* avcodec_send_packet() and avcodec_receive_frame() results that are not
 * errors (an error stays negative) */
enum {
	OBS_MEDIA_DECODE_OK = 0,
	OBS_MEDIA_DECODE_AGAIN = 1,
	OBS_MEDIA_DECODE_END = 2,
};

enum {
	OBS_MEDIA_DECODE_SIDE_DATA_OTHER = 0,
	OBS_MEDIA_DECODE_SIDE_DATA_MASTERING = 1,
	OBS_MEDIA_DECODE_SIDE_DATA_LIGHT_LEVEL = 2,
};

enum {
	OBS_MEDIA_DECODE_LOG_NO_CONTEXT = 0,
	OBS_MEDIA_DECODE_LOG_NO_CODEC = 1,
	OBS_MEDIA_DECODE_LOG_OPEN_FAILED = 2,
	OBS_MEDIA_DECODE_LOG_NO_FRAME = 3,
	OBS_MEDIA_DECODE_LOG_NO_HW_FRAME = 4,
	OBS_MEDIA_DECODE_LOG_NO_PACKET = 5,
};

struct obs_media_decode_stream {
	int32_t codec;
	AVRational time_base;
};

struct obs_media_decode_side_data {
	int32_t kind;
	bool has_luminance;
	AVRational max_luminance;
	uint32_t max_cll;
};

struct obs_media_decode_hw_config {
	/* index into obs_media_decode_hw_types, -1 for any other type */
	int32_t device;
	int32_t format;
	bool device_ctx;
};

struct obs_media_decode_frame {
	int64_t best_effort_timestamp;
	int64_t duration;
	int32_t nb_samples;
	int32_t sample_rate;
	int32_t format;
};

struct mp_decode *obs_media_decode_of(mp_media_t *m, bool audio);
bool obs_media_decode_at_end(const mp_media_t *m);
int obs_media_decode_speed(const mp_media_t *m);
bool obs_media_decode_low_latency(const mp_media_t *m);
void obs_media_decode_publish_next_pts(struct mp_decode *d, int64_t next_pts);
void obs_media_decode_recycle(mp_media_t *m, AVPacket *pkt);
AVStream *obs_media_decode_find_stream(const mp_media_t *m, bool audio);
void obs_media_decode_stream_info(const AVStream *stream, struct obs_media_decode_stream *out);
bool obs_media_decode_stream_has_alpha(const AVStream *stream);
bool obs_media_decode_side_data(const AVStream *stream, int index, struct obs_media_decode_side_data *out);
const AVCodec *obs_media_decode_find_codec(const AVStream *stream);
const AVCodec *obs_media_decode_find_codec_by_name(const char *name);
const char *obs_media_decode_wrapper_name(const AVCodec *codec);
bool obs_media_decode_hw_config(const AVCodec *codec, int index, struct obs_media_decode_hw_config *out);
AVBufferRef *obs_media_decode_device_new(int device);
void obs_media_decode_device_free(AVBufferRef *device);
AVCodecContext *obs_media_decode_context_new(const AVCodec *codec);
void obs_media_decode_context_free(AVCodecContext *c);
int obs_media_decode_context_parameters(AVCodecContext *c, const AVStream *stream);
void obs_media_decode_context_copy_opaque(AVCodecContext *c);
void obs_media_decode_context_device(AVCodecContext *c, AVBufferRef *device, struct mp_decode *d);
int obs_media_decode_context_threads(const AVCodecContext *c);
void obs_media_decode_context_auto_threads(AVCodecContext *c);
void obs_media_decode_context_low_delay(AVCodecContext *c);
int obs_media_decode_context_open(AVCodecContext *c, const AVCodec *codec);
void obs_media_decode_context_flush(AVCodecContext *c);
void obs_media_decode_context_time_base(const AVCodecContext *c, AVRational *out);
int obs_media_decode_send(AVCodecContext *c, const AVPacket *pkt);
int obs_media_decode_receive(AVCodecContext *c, AVFrame *frame);
AVPacket *obs_media_decode_packet_new(void);
void obs_media_decode_packet_free(AVPacket *pkt);
void obs_media_decode_packet_unref(AVPacket *pkt);
int obs_media_decode_packet_ref(AVPacket *dst, const AVPacket *src);
int obs_media_decode_packet_size(const AVPacket *pkt);
void obs_media_decode_packet_advance(AVPacket *pkt, int size);
void obs_media_decode_packet_end(AVPacket *pkt);
void obs_media_decode_packet_tag_key(AVPacket *pkt);
AVFrame *obs_media_decode_frame_new(void);
void obs_media_decode_frame_free(AVFrame *frame);
void obs_media_decode_frame_unref(AVFrame *frame);
void obs_media_decode_frame_info(const AVFrame *frame, struct obs_media_decode_frame *out);
bool obs_media_decode_frame_is_key(const AVFrame *frame);
bool obs_media_decode_frame_of_key_packet(const AVFrame *frame);
int obs_media_decode_frame_download(AVFrame *dst, const AVFrame *src);
int obs_media_decode_frame_copy_props(AVFrame *dst, const AVFrame *src);
int64_t obs_media_decode_rescale(int64_t a, AVRational from, AVRational to);
void obs_media_decode_log(int what, bool audio, int err);

/* In the order of HW_PRIORITY in decode.rs. */
static const enum AVHWDeviceType obs_media_decode_hw_types[] = {
	AV_HWDEVICE_TYPE_CUDA,  AV_HWDEVICE_TYPE_D3D11VA, AV_HWDEVICE_TYPE_DXVA2,        AV_HWDEVICE_TYPE_VAAPI,
	AV_HWDEVICE_TYPE_VDPAU, AV_HWDEVICE_TYPE_QSV,     AV_HWDEVICE_TYPE_VIDEOTOOLBOX,
};

/* AVPacket.opaque of a keyframe packet, for decoders with key_from_packet */
static char obs_media_decode_key_tag;

/* The media the decoder belongs to */

struct mp_decode *obs_media_decode_of(mp_media_t *m, bool audio)
{
	return audio ? &m->a : &m->v;
}

bool obs_media_decode_at_end(const mp_media_t *m)
{
	return m->eof;
}

int obs_media_decode_speed(const mp_media_t *m)
{
	return m->speed;
}

bool obs_media_decode_low_latency(const mp_media_t *m)
{
	return !m->is_local_file && m->buffering == 0;
}

/* Status queries read next_pts under the same mutex. */
void obs_media_decode_publish_next_pts(struct mp_decode *d, int64_t next_pts)
{
	pthread_mutex_lock(&d->m->mutex);
	d->next_pts = next_pts;
	pthread_mutex_unlock(&d->m->mutex);
}

extern void mp_media_free_packet(mp_media_t *m, AVPacket *pkt);

void obs_media_decode_recycle(mp_media_t *m, AVPacket *pkt)
{
	mp_media_free_packet(m, pkt);
}

/* Streams and codecs, borrowed from the format context and libavcodec */

AVStream *obs_media_decode_find_stream(const mp_media_t *m, bool audio)
{
	int ret = av_find_best_stream(m->fmt, audio ? AVMEDIA_TYPE_AUDIO : AVMEDIA_TYPE_VIDEO, -1, -1, NULL, 0);
	return ret < 0 ? NULL : m->fmt->streams[ret];
}

void obs_media_decode_stream_info(const AVStream *stream, struct obs_media_decode_stream *out)
{
	switch (stream->codecpar->codec_id) {
	case AV_CODEC_ID_VP8:
		out->codec = OBS_MEDIA_DECODE_CODEC_VP8;
		break;
	case AV_CODEC_ID_VP9:
		out->codec = OBS_MEDIA_DECODE_CODEC_VP9;
		break;
	case AV_CODEC_ID_PNG:
	case AV_CODEC_ID_TIFF:
	case AV_CODEC_ID_JPEG2000:
	case AV_CODEC_ID_MPEG4:
	case AV_CODEC_ID_WEBP:
		out->codec = OBS_MEDIA_DECODE_CODEC_ONE_THREAD;
		break;
	default:
		out->codec = OBS_MEDIA_DECODE_CODEC_OTHER;
		break;
	}
	out->time_base = stream->time_base;
}

bool obs_media_decode_stream_has_alpha(const AVStream *stream)
{
	const AVDictionaryEntry *tag = av_dict_get(stream->metadata, "alpha_mode", NULL, AV_DICT_IGNORE_SUFFIX);
	return tag && strcmp(tag->value, "1") == 0;
}

/* Entry `index` of the stream's side data; false past the last one. */
bool obs_media_decode_side_data(const AVStream *stream, int index, struct obs_media_decode_side_data *out)
{
	if (index >= stream->codecpar->nb_coded_side_data)
		return false;

	const AVPacketSideData *const sd = &stream->codecpar->coded_side_data[index];
	switch (sd->type) {
	case AV_PKT_DATA_MASTERING_DISPLAY_METADATA: {
		const AVMasteringDisplayMetadata *mastering = (const AVMasteringDisplayMetadata *)sd->data;
		out->kind = OBS_MEDIA_DECODE_SIDE_DATA_MASTERING;
		out->has_luminance = mastering->has_luminance != 0;
		out->max_luminance = mastering->max_luminance;
		break;
	}
	case AV_PKT_DATA_CONTENT_LIGHT_LEVEL: {
		const AVContentLightMetadata *const md = (const AVContentLightMetadata *)sd->data;
		out->kind = OBS_MEDIA_DECODE_SIDE_DATA_LIGHT_LEVEL;
		out->max_cll = md->MaxCLL;
		break;
	}
	default:
		out->kind = OBS_MEDIA_DECODE_SIDE_DATA_OTHER;
		break;
	}
	return true;
}

const AVCodec *obs_media_decode_find_codec(const AVStream *stream)
{
	return avcodec_find_decoder(stream->codecpar->codec_id);
}

const AVCodec *obs_media_decode_find_codec_by_name(const char *name)
{
	return avcodec_find_decoder_by_name(name);
}

const char *obs_media_decode_wrapper_name(const AVCodec *codec)
{
	return codec->wrapper_name;
}

/* Hardware configuration `index` of the codec; false past the last one. */
bool obs_media_decode_hw_config(const AVCodec *codec, int index, struct obs_media_decode_hw_config *out)
{
	const AVCodecHWConfig *config = avcodec_get_hw_config(codec, index);
	if (!config)
		return false;

	out->device = -1;
	for (int i = 0; i < (int)(sizeof(obs_media_decode_hw_types) / sizeof(obs_media_decode_hw_types[0])); i++) {
		if (obs_media_decode_hw_types[i] == config->device_type)
			out->device = i;
	}
	out->format = (int32_t)config->pix_fmt;
	out->device_ctx = (config->methods & AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX) != 0;
	return true;
}

/* Hardware devices: a new reference, NULL if the device cannot be opened */

AVBufferRef *obs_media_decode_device_new(int device)
{
	AVBufferRef *hw_ctx = NULL;
	int ret = av_hwdevice_ctx_create(&hw_ctx, obs_media_decode_hw_types[device], NULL, NULL, 0);
	return ret == 0 ? hw_ctx : NULL;
}

void obs_media_decode_device_free(AVBufferRef *device)
{
	av_buffer_unref(&device);
}

/* Codec contexts */

AVCodecContext *obs_media_decode_context_new(const AVCodec *codec)
{
	return avcodec_alloc_context3(codec);
}

void obs_media_decode_context_free(AVCodecContext *c)
{
	avcodec_free_context(&c);
}

int obs_media_decode_context_parameters(AVCodecContext *c, const AVStream *stream)
{
	int ret = avcodec_parameters_to_context(c, stream->codecpar);
	if (ret < 0)
		return ret;

	/* Without it the decoder cannot move the time stamp of a frame it
	 * trims (the decoder delay at the start of an .mp3), so that frame
	 * keeps the time stamp of the untrimmed one. */
	c->pkt_timebase = stream->time_base;
	return ret;
}

/* FFmpeg hands each packet's opaque value to the frame decoded from it. */
void obs_media_decode_context_copy_opaque(AVCodecContext *c)
{
	c->flags |= AV_CODEC_FLAG_COPY_OPAQUE;
}

void obs_media_decode_context_device(AVCodecContext *c, AVBufferRef *device, struct mp_decode *d)
{
	c->hw_device_ctx = av_buffer_ref(device);
	c->opaque = d;
}

int obs_media_decode_context_threads(const AVCodecContext *c)
{
	return c->thread_count;
}

void obs_media_decode_context_auto_threads(AVCodecContext *c)
{
	c->thread_count = 0;
}

/* An unbuffered live stream wants each frame as soon as its packet is
 * decoded; frame threading holds back one frame per thread (#6564). */
void obs_media_decode_context_low_delay(AVCodecContext *c)
{
	c->thread_type = FF_THREAD_SLICE;
	c->flags |= AV_CODEC_FLAG_LOW_DELAY;
}

int obs_media_decode_context_open(AVCodecContext *c, const AVCodec *codec)
{
	return avcodec_open2(c, codec, NULL);
}

void obs_media_decode_context_flush(AVCodecContext *c)
{
	avcodec_flush_buffers(c);
}

void obs_media_decode_context_time_base(const AVCodecContext *c, AVRational *out)
{
	*out = c->time_base;
}

static int obs_media_decode_status(int ret)
{
	if (ret == AVERROR(EAGAIN))
		return OBS_MEDIA_DECODE_AGAIN;
	if (ret == AVERROR_EOF)
		return OBS_MEDIA_DECODE_END;
	return ret;
}

int obs_media_decode_send(AVCodecContext *c, const AVPacket *pkt)
{
	return obs_media_decode_status(avcodec_send_packet(c, pkt));
}

int obs_media_decode_receive(AVCodecContext *c, AVFrame *frame)
{
	return obs_media_decode_status(avcodec_receive_frame(c, frame));
}

/* Packets */

AVPacket *obs_media_decode_packet_new(void)
{
	return av_packet_alloc();
}

void obs_media_decode_packet_free(AVPacket *pkt)
{
	av_packet_free(&pkt);
}

void obs_media_decode_packet_unref(AVPacket *pkt)
{
	av_packet_unref(pkt);
}

int obs_media_decode_packet_ref(AVPacket *dst, const AVPacket *src)
{
	return av_packet_ref(dst, src);
}

int obs_media_decode_packet_size(const AVPacket *pkt)
{
	return pkt->size;
}

void obs_media_decode_packet_advance(AVPacket *pkt, int size)
{
	pkt->data += size;
	pkt->size -= size;
}

/* The packet that tells the decoder to give out its last frames */
void obs_media_decode_packet_end(AVPacket *pkt)
{
	pkt->data = NULL;
	pkt->size = 0;
}

void obs_media_decode_packet_tag_key(AVPacket *pkt)
{
	pkt->opaque = (pkt->flags & AV_PKT_FLAG_KEY) ? &obs_media_decode_key_tag : NULL;
}

/* Frames */

AVFrame *obs_media_decode_frame_new(void)
{
	return av_frame_alloc();
}

void obs_media_decode_frame_free(AVFrame *frame)
{
	av_frame_free(&frame);
}

void obs_media_decode_frame_unref(AVFrame *frame)
{
	av_frame_unref(frame);
}

void obs_media_decode_frame_info(const AVFrame *frame, struct obs_media_decode_frame *out)
{
	out->best_effort_timestamp = frame->best_effort_timestamp;
	out->duration = frame->duration;
	out->nb_samples = frame->nb_samples;
	out->sample_rate = frame->sample_rate;
	out->format = frame->format;
}

bool obs_media_decode_frame_is_key(const AVFrame *frame)
{
	return (frame->flags & AV_FRAME_FLAG_KEY) != 0;
}

bool obs_media_decode_frame_of_key_packet(const AVFrame *frame)
{
	return frame->opaque == &obs_media_decode_key_tag;
}

int obs_media_decode_frame_download(AVFrame *dst, const AVFrame *src)
{
	return av_hwframe_transfer_data(dst, src, 0);
}

int obs_media_decode_frame_copy_props(AVFrame *dst, const AVFrame *src)
{
	return av_frame_copy_props(dst, src);
}

int64_t obs_media_decode_rescale(int64_t a, AVRational from, AVRational to)
{
	return av_rescale_q(a, from, to);
}

void obs_media_decode_log(int what, bool audio, int err)
{
	const char *type = av_get_media_type_string(audio ? AVMEDIA_TYPE_AUDIO : AVMEDIA_TYPE_VIDEO);

	switch (what) {
	case OBS_MEDIA_DECODE_LOG_NO_CONTEXT:
		blog(LOG_WARNING, "MP: Failed to allocate context");
		break;
	case OBS_MEDIA_DECODE_LOG_NO_CODEC:
		blog(LOG_WARNING, "MP: Failed to find %s codec", type);
		break;
	case OBS_MEDIA_DECODE_LOG_OPEN_FAILED:
		blog(LOG_WARNING, "MP: Failed to open %s decoder: %s", type, av_err2str(err));
		break;
	case OBS_MEDIA_DECODE_LOG_NO_FRAME:
		blog(LOG_WARNING, "MP: Failed to allocate %s frame", type);
		break;
	case OBS_MEDIA_DECODE_LOG_NO_HW_FRAME:
		blog(LOG_WARNING, "MP: Failed to allocate %s hw frame", type);
		break;
	case OBS_MEDIA_DECODE_LOG_NO_PACKET:
		blog(LOG_WARNING, "MP: Failed to allocate %s packet", type);
		break;
	default:
		break;
	}
}
