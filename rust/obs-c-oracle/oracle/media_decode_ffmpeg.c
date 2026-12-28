/* Test-only FFmpeg and media-file stand-in for shared/media-playback's decoder
 * (media_decode_env.h). A test opens a media with a script (the stream, the
 * codec, the hardware and which calls fail) and hands the decoder packets that
 * carry what the codec makes of them. Both the original C and the Rust port
 * call this code, so Tier 3 compares the log of their calls, and the number of
 * objects still alive shows a leak or a double free. One media at a time: the
 * log and the counter are global. */
#include <inttypes.h>
#include <limits.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>

#include "media_decode_env.h"

#define DECODE_MAX_SIDE_DATA 3
#define DECODE_MAX_FRAMES 256
#define DECODE_LOG_SIZE 32768

/* Mirrored by OracleDecodeSideData in rust/obs-c-oracle/src/media_decode.rs. */
struct oracle_decode_side_data {
	int32_t type;
	bool has_luminance;
	AVRational max_luminance;
	uint32_t max_cll;
};

/* Mirrored by OracleDecodeScript. */
struct oracle_decode_script {
	int32_t codec_id;
	bool has_stream;
	bool alpha;
	bool has_codec;
	bool has_libvpx;
	bool has_context;
	AVRational time_base;
	AVRational context_time_base;
	uint32_t nb_side_data;
	struct oracle_decode_side_data side_data[DECODE_MAX_SIDE_DATA];
	/* Bit N: AVHWDeviceType N. The codec has a configuration for it, that
	 * configuration uses a device context, and the device opens. */
	uint32_t hw_configs;
	uint32_t hw_device_ctx;
	uint32_t hw_opens;
	int32_t parameters_ret;
	int32_t open_ret;
	/* The result of avcodec_open2 when a device context is attached. */
	int32_t open_hw_ret;
	int32_t threads;
	/* Frames the codec holds back until it is drained. */
	uint32_t delay;
	/* The Nth frame or packet allocation fails, counted from 1. */
	uint32_t frame_fails;
	uint32_t packet_fails;
	int32_t buffering;
	int32_t speed;
	bool local_file;
};

/* Mirrored by OracleDecodePacket. */
struct oracle_decode_packet {
	int32_t size;
	bool key;
	/* What avcodec_send_packet returns; 1 is AVERROR(EAGAIN), whose value
	 * is the host's. */
	int32_t send_ret;
	/* The frames in it, then this result if it is not 0 (1 as above). */
	uint32_t frames;
	int32_t receive_ret;
	int64_t pts;
	int64_t step;
	int64_t duration;
	int32_t nb_samples;
	int32_t sample_rate;
	bool frame_key;
	/* The codec gives a frame in memory although it has a device. */
	bool software;
	int32_t transfer_ret;
	int32_t props_ret;
};

/* Mirrored by OracleDecodeState. */
struct oracle_decode_state {
	bool has_stream;
	bool has_context;
	bool has_device;
	bool frame_ready;
	bool eof;
	bool hw;
	bool key_from_packet;
	bool packet_pending;
	uint16_t max_luminance;
	int32_t hw_format;
	/* 0: NULL, 1: sw_frame, 2: hw_frame, -1: something else */
	int32_t in_frame;
	int32_t frame;
	int64_t frame_pts;
	int64_t next_pts;
	int64_t last_duration;
	int32_t thread_count;
	int32_t thread_type;
	int32_t flags;
	/* `frame`, while frame_ready */
	int32_t format;
	int64_t timestamp;
};

struct mp_media *oracle_decode_media_new(const struct oracle_decode_script *script);
void oracle_decode_media_free(struct mp_media *media);
void oracle_decode_media_set_eof(struct mp_media *media, bool eof);
AVPacket *oracle_decode_packet_new(const struct oracle_decode_packet *spec);
void oracle_decode_state(const struct mp_decode *d, struct oracle_decode_state *out);
const void *oracle_decode_frame(const struct mp_decode *d);
size_t oracle_decode_log(char *out, size_t size);
void oracle_decode_log_clear(void);
int64_t oracle_decode_live(void);

struct AVBufferRef {
	int refs;
	struct oracle_decode_packet packet;
};

struct queued_frame {
	int ret;
	bool key;
	bool software;
	void *opaque;
	int64_t pts;
	int64_t duration;
	int nb_samples;
	int sample_rate;
	int transfer_ret;
	int props_ret;
};

struct fake_context {
	AVCodecContext c;
	struct queued_frame frames[DECODE_MAX_FRAMES];
	uint32_t first;
	uint32_t count;
	bool draining;
};

/* An AVFrame and what a download of it returns. */
struct fake_frame {
	AVFrame f;
	int transfer_ret;
	int props_ret;
};

static struct oracle_decode_script script;
static char call_log[DECODE_LOG_SIZE];
static size_t call_log_len;
static int64_t live;
static uint32_t frame_allocations;
static uint32_t packet_allocations;
/* The type of the device opened last. */
static int opened_type;

static AVCodecParameters parameters;
static AVStream stream;
static AVStream *streams[1] = {&stream};
static AVFormatContext format;
static AVPacketSideData side_data[DECODE_MAX_SIDE_DATA];
static AVMasteringDisplayMetadata mastering[DECODE_MAX_SIDE_DATA];
static AVContentLightMetadata light_level[DECODE_MAX_SIDE_DATA];
static AVCodec native_codec;
static AVCodec libvpx_codec;

#if defined(__GNUC__) || defined(__clang__)
#define DECODE_PRINTF(fmt, args) __attribute__((format(printf, fmt, args)))
#else
#define DECODE_PRINTF(fmt, args)
#endif

static void record_args(const char *prefix, const char *fmt, va_list args) DECODE_PRINTF(2, 0);

static void record_args(const char *prefix, const char *fmt, va_list args)
{
	if (call_log_len + 256 > DECODE_LOG_SIZE)
		return;
	call_log_len += (size_t)snprintf(call_log + call_log_len, 32, "%s", prefix);
	int n = vsnprintf(call_log + call_log_len, 200, fmt, args);
	call_log_len += n < 0 ? 0 : n > 199 ? 199 : (size_t)n;
	call_log[call_log_len++] = '\n';
}

static void record(const char *fmt, ...) DECODE_PRINTF(1, 2);

static void record(const char *fmt, ...)
{
	va_list args;
	va_start(args, fmt);
	record_args("", fmt, args);
	va_end(args);
}

void oracle_decode_blog(int log_level, const char *fmt, ...) DECODE_PRINTF(2, 3);

void oracle_decode_blog(int log_level, const char *fmt, ...)
{
	char prefix[32];
	va_list args;
	snprintf(prefix, sizeof(prefix), "blog %d ", log_level);
	va_start(args, fmt);
	record_args(prefix, fmt, args);
	va_end(args);
}

size_t oracle_decode_log(char *out, size_t size)
{
	size_t n = call_log_len < size ? call_log_len : size;
	memcpy(out, call_log, n);
	return n;
}

void oracle_decode_log_clear(void)
{
	call_log_len = 0;
}

int64_t oracle_decode_live(void)
{
	return live;
}

/* The media file */

struct mp_media *oracle_decode_media_new(const struct oracle_decode_script *new_script)
{
	script = *new_script;
	call_log_len = 0;
	live = 0;
	frame_allocations = 0;
	packet_allocations = 0;
	opened_type = AV_HWDEVICE_TYPE_NONE;

	memset(&parameters, 0, sizeof(parameters));
	parameters.codec_id = (enum AVCodecID)script.codec_id;
	parameters.coded_side_data = side_data;
	parameters.nb_coded_side_data = (int)script.nb_side_data;
	for (uint32_t i = 0; i < script.nb_side_data; i++) {
		const struct oracle_decode_side_data *s = &script.side_data[i];
		side_data[i].type = (enum AVPacketSideDataType)s->type;
		if (s->type == AV_PKT_DATA_MASTERING_DISPLAY_METADATA) {
			mastering[i].max_luminance = s->max_luminance;
			mastering[i].has_luminance = s->has_luminance;
			side_data[i].data = (uint8_t *)&mastering[i];
		} else {
			light_level[i].MaxCLL = s->max_cll;
			side_data[i].data = (uint8_t *)&light_level[i];
		}
	}
	stream.codecpar = &parameters;
	stream.time_base = script.time_base;
	format.streams = streams;
	format.nb_streams = 1;
	native_codec = (AVCodec){.name = "native", .id = parameters.codec_id};
	libvpx_codec = (AVCodec){.name = "libvpx", .wrapper_name = "libvpx", .id = parameters.codec_id};

	struct mp_media *media = calloc(1, sizeof(*media));
	pthread_mutex_init(&media->mutex, NULL);
	media->fmt = &format;
	media->buffering = script.buffering;
	media->speed = script.speed;
	media->is_local_file = script.local_file;
	/* mp_decode_init must not trust what the decoders held before. */
	memset(&media->v, 0xa5, sizeof(media->v));
	memset(&media->a, 0xa5, sizeof(media->a));
	return media;
}

void oracle_decode_media_free(struct mp_media *media)
{
	pthread_mutex_destroy(&media->mutex);
	free(media);
}

void oracle_decode_media_set_eof(struct mp_media *media, bool eof)
{
	media->eof = eof;
}

/* The real one keeps the packet in a pool; here its life ends. */
void mp_media_free_packet(struct mp_media *media, AVPacket *pkt)
{
	record("recycle media=%d data=%d size=%d", media != NULL, pkt->buf != NULL, pkt->size);
	av_packet_unref(pkt);
	free(pkt);
	live--;
}

static int which_frame(const struct mp_decode *d, const AVFrame *frame)
{
	if (!frame)
		return 0;
	return frame == d->sw_frame ? 1 : frame == d->hw_frame ? 2 : -1;
}

void oracle_decode_state(const struct mp_decode *d, struct oracle_decode_state *out)
{
	memset(out, 0, sizeof(*out));
	out->has_stream = d->stream != NULL;
	out->has_context = d->decoder != NULL;
	out->has_device = d->hw_ctx != NULL;
	out->frame_ready = d->frame_ready;
	out->eof = d->eof;
	out->hw = d->hw;
	out->key_from_packet = d->key_from_packet;
	out->packet_pending = d->packet_pending;
	out->max_luminance = d->max_luminance;
	out->hw_format = (int32_t)d->hw_format;
	out->in_frame = which_frame(d, d->in_frame);
	out->frame = which_frame(d, d->frame);
	out->frame_pts = d->frame_pts;
	out->next_pts = d->next_pts;
	out->last_duration = d->last_duration;
	if (d->decoder) {
		out->thread_count = d->decoder->thread_count;
		out->thread_type = d->decoder->thread_type;
		out->flags = d->decoder->flags;
	}
	if (d->frame_ready) {
		out->format = d->frame->format;
		out->timestamp = d->frame->best_effort_timestamp;
	}
}

const void *oracle_decode_frame(const struct mp_decode *d)
{
	return d->frame;
}

/* Buffers */

static AVBufferRef *new_buffer(void)
{
	AVBufferRef *buf = calloc(1, sizeof(*buf));
	buf->refs = 1;
	live++;
	return buf;
}

AVBufferRef *av_buffer_ref(const AVBufferRef *buf)
{
	AVBufferRef *shared = (AVBufferRef *)(uintptr_t)buf;
	shared->refs++;
	live++;
	return shared;
}

void av_buffer_unref(AVBufferRef **buf)
{
	if (!*buf)
		return;
	live--;
	if (--(*buf)->refs == 0)
		free(*buf);
	*buf = NULL;
}

/* Packets */

static AVPacket *new_packet(void)
{
	live++;
	return calloc(1, sizeof(AVPacket));
}

AVPacket *oracle_decode_packet_new(const struct oracle_decode_packet *spec)
{
	static uint8_t bytes[1];
	AVPacket *pkt = new_packet();
	pkt->buf = new_buffer();
	pkt->buf->packet = *spec;
	pkt->data = bytes;
	pkt->size = spec->size;
	pkt->flags = spec->key ? AV_PKT_FLAG_KEY : 0;
	return pkt;
}

AVPacket *av_packet_alloc(void)
{
	bool ok = ++packet_allocations != script.packet_fails;
	record("av_packet_alloc %d", ok);
	return ok ? new_packet() : NULL;
}

void av_packet_free(AVPacket **pkt)
{
	if (!*pkt)
		return;
	record("av_packet_free");
	av_packet_unref(*pkt);
	free(*pkt);
	*pkt = NULL;
	live--;
}

/* Not in the log, nor is whether a freed packet had data: the port releases
 * one reference that the C leaks (the parity test's header). */
void av_packet_unref(AVPacket *pkt)
{
	av_buffer_unref(&pkt->buf);
	memset(pkt, 0, sizeof(*pkt));
}

/* As in FFmpeg, `dst` is overwritten: data it still had is leaked. */
int av_packet_ref(AVPacket *dst, const AVPacket *src)
{
	record("av_packet_ref size=%d", src->size);
	*dst = *src;
	dst->buf = av_buffer_ref(src->buf);
	return 0;
}

/* Frames */

AVFrame *av_frame_alloc(void)
{
	bool ok = ++frame_allocations != script.frame_fails;
	record("av_frame_alloc %d", ok);
	if (!ok)
		return NULL;
	live++;
	struct fake_frame *frame = calloc(1, sizeof(*frame));
	frame->f.format = -1;
	return &frame->f;
}

/* Not in the log: mp_decode_free calls it before av_free(). */
void av_frame_unref(AVFrame *frame)
{
	struct fake_frame *fake = (struct fake_frame *)frame;
	av_buffer_unref(&frame->buf);
	memset(fake, 0, sizeof(*fake));
	frame->format = -1;
}

void av_free(void *ptr)
{
	record("frame freed clean=%d", ((AVFrame *)ptr)->buf == NULL);
	free(ptr);
	live--;
}

void av_frame_free(AVFrame **frame)
{
	if (!*frame)
		return;
	av_frame_unref(*frame);
	av_free(*frame);
	*frame = NULL;
}

int av_hwframe_transfer_data(AVFrame *dst, const AVFrame *src, int flags)
{
	int ret = ((const struct fake_frame *)src)->transfer_ret;
	record("av_hwframe_transfer_data clean=%d flags=%d ret=%d", dst->buf == NULL, flags, ret);
	if (ret == 0) {
		dst->buf = new_buffer();
		dst->format = AV_PIX_FMT_YUV420P;
	}
	return ret;
}

int av_frame_copy_props(AVFrame *dst, const AVFrame *src)
{
	int ret = ((const struct fake_frame *)src)->props_ret;
	record("av_frame_copy_props ret=%d", ret);
	dst->flags = src->flags;
	dst->opaque = src->opaque;
	dst->best_effort_timestamp = src->best_effort_timestamp;
	dst->duration = src->duration;
	return ret;
}

/* Streams and codecs */

int av_find_best_stream(AVFormatContext *ic, enum AVMediaType type, int wanted_stream_nb, int related_stream,
			const AVCodec **decoder_ret, int flags)
{
	record("av_find_best_stream ic=%d type=%d %d %d %d %d", ic == &format, (int)type, wanted_stream_nb,
	       related_stream, decoder_ret != NULL, flags);
	return script.has_stream ? 0 : AVERROR(ENOENT);
}

AVDictionaryEntry *av_dict_get(const AVDictionary *m, const char *key, const AVDictionaryEntry *prev, int flags)
{
	static char tag[] = "alpha_mode";
	static char on[] = "1";
	static char off[] = "0";
	static AVDictionaryEntry entry;
	record("av_dict_get %s %d %d", key, prev != NULL, flags);
	(void)m;
	entry.key = tag;
	entry.value = script.alpha ? on : off;
	return &entry;
}

const char *av_get_media_type_string(enum AVMediaType media_type)
{
	return media_type == AVMEDIA_TYPE_AUDIO ? "audio" : "video";
}

const AVCodec *avcodec_find_decoder(enum AVCodecID id)
{
	record("avcodec_find_decoder %d", (int)id);
	return script.has_codec ? &native_codec : NULL;
}

const AVCodec *avcodec_find_decoder_by_name(const char *name)
{
	record("avcodec_find_decoder_by_name %s", name);
	return script.has_libvpx ? &libvpx_codec : NULL;
}

const AVCodecHWConfig *avcodec_get_hw_config(const AVCodec *codec, int index)
{
	static AVCodecHWConfig config;
	(void)codec;
	for (int type = AV_HWDEVICE_TYPE_VDPAU; type <= AV_HWDEVICE_TYPE_DRM; type++) {
		if (!(script.hw_configs & (1u << type)) || index--)
			continue;
		config.device_type = (enum AVHWDeviceType)type;
		config.pix_fmt = (enum AVPixelFormat)(100 + type);
		config.methods = script.hw_device_ctx & (1u << type) ? AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX : 2;
		return &config;
	}
	return NULL;
}

int av_hwdevice_ctx_create(AVBufferRef **device_ctx, enum AVHWDeviceType type, const char *device, AVDictionary *opts,
			   int flags)
{
	bool ok = (script.hw_opens & (1u << type)) != 0;
	record("av_hwdevice_ctx_create %d device=%d opts=%d flags=%d ok=%d", (int)type, device != NULL, opts != NULL,
	       flags, ok);
	*device_ctx = ok ? new_buffer() : NULL;
	if (ok)
		opened_type = (int)type;
	return ok ? 0 : AVERROR(ENODEV);
}

/* Codec contexts */

AVCodecContext *avcodec_alloc_context3(const AVCodec *codec)
{
	record("avcodec_alloc_context3 %s %d", codec->name, script.has_context);
	if (!script.has_context)
		return NULL;
	live++;
	struct fake_context *fake = calloc(1, sizeof(*fake));
	fake->c.codec = codec;
	fake->c.thread_count = 1;
	fake->c.thread_type = 3;
	return &fake->c;
}

void avcodec_free_context(AVCodecContext **avctx)
{
	if (!*avctx)
		return;
	record("avcodec_free_context");
	av_buffer_unref(&(*avctx)->hw_device_ctx);
	free(*avctx);
	*avctx = NULL;
	live--;
}

int avcodec_parameters_to_context(AVCodecContext *codec, const AVCodecParameters *par)
{
	record("avcodec_parameters_to_context %d", par == &parameters);
	codec->codec_id = par->codec_id;
	codec->thread_count = script.threads;
	codec->time_base = script.context_time_base;
	return script.parameters_ret;
}

int avcodec_open2(AVCodecContext *avctx, const AVCodec *codec, AVDictionary **options)
{
	record("avcodec_open2 %s options=%d flags=%d threads=%d,%d opaque=%d device=%d time_base=%d/%d", codec->name,
	       options != NULL, avctx->flags, avctx->thread_count, avctx->thread_type, avctx->opaque != NULL,
	       avctx->hw_device_ctx != NULL, avctx->pkt_timebase.num, avctx->pkt_timebase.den);
	return avctx->hw_device_ctx ? script.open_hw_ret : script.open_ret;
}

void avcodec_flush_buffers(AVCodecContext *avctx)
{
	struct fake_context *fake = (struct fake_context *)avctx;
	record("avcodec_flush_buffers");
	fake->first = 0;
	fake->count = 0;
	fake->draining = false;
}

static void queue_frame(struct fake_context *fake, struct queued_frame frame)
{
	if (fake->count < DECODE_MAX_FRAMES)
		fake->frames[(fake->first + fake->count++) % DECODE_MAX_FRAMES] = frame;
}

static int result(int32_t ret)
{
	return ret == 1 ? AVERROR(EAGAIN) : ret;
}

int avcodec_send_packet(AVCodecContext *avctx, const AVPacket *avpkt)
{
	struct fake_context *fake = (struct fake_context *)avctx;
	record("avcodec_send_packet data=%d size=%d", avpkt->data != NULL, avpkt->size);
	if (fake->draining)
		return AVERROR_EOF;
	if (!avpkt->data || !avpkt->size) {
		fake->draining = true;
		return 0;
	}

	const struct oracle_decode_packet *spec = &avpkt->buf->packet;
	if (spec->send_ret != 0)
		return result(spec->send_ret);
	struct queued_frame frame = {
		.key = spec->frame_key,
		.software = spec->software,
		.opaque = avctx->flags & AV_CODEC_FLAG_COPY_OPAQUE ? avpkt->opaque : NULL,
		.pts = spec->pts,
		.duration = spec->duration,
		.nb_samples = spec->nb_samples,
		.sample_rate = spec->sample_rate,
		.transfer_ret = spec->transfer_ret,
		.props_ret = spec->props_ret,
	};
	for (uint32_t i = 0; i < spec->frames; i++) {
		queue_frame(fake, frame);
		if (frame.pts != AV_NOPTS_VALUE)
			frame.pts += spec->step;
	}
	if (spec->receive_ret != 0) {
		frame.ret = spec->receive_ret;
		queue_frame(fake, frame);
	}
	return 0;
}

int avcodec_receive_frame(AVCodecContext *avctx, AVFrame *frame)
{
	struct fake_context *fake = (struct fake_context *)avctx;
	av_frame_unref(frame);
	if (fake->count <= (fake->draining ? 0 : script.delay)) {
		record("avcodec_receive_frame %s", fake->draining ? "end" : "again");
		return fake->draining ? AVERROR_EOF : AVERROR(EAGAIN);
	}

	const struct queued_frame *next = &fake->frames[fake->first];
	fake->first = (fake->first + 1) % DECODE_MAX_FRAMES;
	fake->count--;
	record("avcodec_receive_frame ret=%d pts=%" PRId64, next->ret, next->pts);
	if (next->ret != 0)
		return result(next->ret);

	struct fake_frame *out = (struct fake_frame *)frame;
	frame->buf = new_buffer();
	frame->format = avctx->hw_device_ctx && !next->software ? 100 + opened_type : AV_PIX_FMT_YUV420P;
	frame->flags = next->key ? AV_FRAME_FLAG_KEY : 0;
	frame->opaque = next->opaque;
	frame->best_effort_timestamp = next->pts;
	frame->duration = next->duration;
	frame->nb_samples = next->nb_samples;
	frame->sample_rate = next->sample_rate;
	out->transfer_ret = next->transfer_ret;
	out->props_ret = next->props_ret;
	return 0;
}

int av_strerror(int errnum, char *errbuf, size_t errbuf_size)
{
	snprintf(errbuf, errbuf_size, "error %d", errnum);
	return 0;
}

/* libavutil/mathematics.c, for AV_ROUND_NEAR_INF. The decoder's tests keep
 * to factors below 2^31 and products below 2^63. */
int64_t av_rescale_q(int64_t a, AVRational bq, AVRational cq)
{
	int64_t b = bq.num * (int64_t)cq.den;
	int64_t c = cq.num * (int64_t)bq.den;
	if (c <= 0 || b < 0)
		return INT64_MIN;
	if (a < 0)
		return (int64_t)(0 - (uint64_t)av_rescale_q(-(a > -INT64_MAX ? a : -INT64_MAX), bq, cq));
	int64_t whole = a / c;
	if (whole && b && whole > INT64_MAX / 2 / b)
		return INT64_MIN;
	return whole * b + (a % c * b + c / 2) / c;
}
