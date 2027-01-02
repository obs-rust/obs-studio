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

static int64_t base_sys_ts = 0;

/* frame-format.h and clock.h name the FFmpeg and libswscale values they map (#7691):
 * they must be theirs. */
_Static_assert(MP_CLOCK_NO_PTS == AV_NOPTS_VALUE, "AV_NOPTS_VALUE");
_Static_assert(MP_AVERROR_EOF == AVERROR_EOF, "AVERROR_EOF");
_Static_assert(MP_AVERROR_EXIT == AVERROR_EXIT, "AVERROR_EXIT");
_Static_assert(MP_AV_PIX_FMT_NONE == AV_PIX_FMT_NONE, "AV_PIX_FMT_NONE");
_Static_assert(MP_AV_PIX_FMT_YUV420P == AV_PIX_FMT_YUV420P, "AV_PIX_FMT_YUV420P");
_Static_assert(MP_AV_PIX_FMT_YUYV422 == AV_PIX_FMT_YUYV422, "AV_PIX_FMT_YUYV422");
_Static_assert(MP_AV_PIX_FMT_YUV422P == AV_PIX_FMT_YUV422P, "AV_PIX_FMT_YUV422P");
_Static_assert(MP_AV_PIX_FMT_YUV444P == AV_PIX_FMT_YUV444P, "AV_PIX_FMT_YUV444P");
_Static_assert(MP_AV_PIX_FMT_UYVY422 == AV_PIX_FMT_UYVY422, "AV_PIX_FMT_UYVY422");
_Static_assert(MP_AV_PIX_FMT_NV12 == AV_PIX_FMT_NV12, "AV_PIX_FMT_NV12");
_Static_assert(MP_AV_PIX_FMT_RGBA == AV_PIX_FMT_RGBA, "AV_PIX_FMT_RGBA");
_Static_assert(MP_AV_PIX_FMT_BGRA == AV_PIX_FMT_BGRA, "AV_PIX_FMT_BGRA");
_Static_assert(MP_AV_PIX_FMT_YUVA420P == AV_PIX_FMT_YUVA420P, "AV_PIX_FMT_YUVA420P");
_Static_assert(MP_AV_PIX_FMT_YUV420P10LE == AV_PIX_FMT_YUV420P10LE, "AV_PIX_FMT_YUV420P10LE");
_Static_assert(MP_AV_PIX_FMT_YUV422P10LE == AV_PIX_FMT_YUV422P10LE, "AV_PIX_FMT_YUV422P10LE");
_Static_assert(MP_AV_PIX_FMT_YUVA422P == AV_PIX_FMT_YUVA422P, "AV_PIX_FMT_YUVA422P");
_Static_assert(MP_AV_PIX_FMT_YUVA444P == AV_PIX_FMT_YUVA444P, "AV_PIX_FMT_YUVA444P");
_Static_assert(MP_AV_PIX_FMT_YVYU422 == AV_PIX_FMT_YVYU422, "AV_PIX_FMT_YVYU422");
_Static_assert(MP_AV_PIX_FMT_BGR0 == AV_PIX_FMT_BGR0, "AV_PIX_FMT_BGR0");
_Static_assert(MP_AV_PIX_FMT_YUV444P12LE == AV_PIX_FMT_YUV444P12LE, "AV_PIX_FMT_YUV444P12LE");
_Static_assert(MP_AV_PIX_FMT_P010LE == AV_PIX_FMT_P010LE, "AV_PIX_FMT_P010LE");
_Static_assert(MP_AV_PIX_FMT_YUVA444P12LE == AV_PIX_FMT_YUVA444P12LE, "AV_PIX_FMT_YUVA444P12LE");
_Static_assert(MP_AV_SAMPLE_FMT_U8 == AV_SAMPLE_FMT_U8, "AV_SAMPLE_FMT_U8");
_Static_assert(MP_AV_SAMPLE_FMT_S16 == AV_SAMPLE_FMT_S16, "AV_SAMPLE_FMT_S16");
_Static_assert(MP_AV_SAMPLE_FMT_S32 == AV_SAMPLE_FMT_S32, "AV_SAMPLE_FMT_S32");
_Static_assert(MP_AV_SAMPLE_FMT_FLT == AV_SAMPLE_FMT_FLT, "AV_SAMPLE_FMT_FLT");
_Static_assert(MP_AV_SAMPLE_FMT_U8P == AV_SAMPLE_FMT_U8P, "AV_SAMPLE_FMT_U8P");
_Static_assert(MP_AV_SAMPLE_FMT_S16P == AV_SAMPLE_FMT_S16P, "AV_SAMPLE_FMT_S16P");
_Static_assert(MP_AV_SAMPLE_FMT_S32P == AV_SAMPLE_FMT_S32P, "AV_SAMPLE_FMT_S32P");
_Static_assert(MP_AV_SAMPLE_FMT_FLTP == AV_SAMPLE_FMT_FLTP, "AV_SAMPLE_FMT_FLTP");
_Static_assert(MP_AVCOL_SPC_BT709 == AVCOL_SPC_BT709, "AVCOL_SPC_BT709");
_Static_assert(MP_AVCOL_SPC_FCC == AVCOL_SPC_FCC, "AVCOL_SPC_FCC");
_Static_assert(MP_AVCOL_SPC_BT470BG == AVCOL_SPC_BT470BG, "AVCOL_SPC_BT470BG");
_Static_assert(MP_AVCOL_SPC_SMPTE170M == AVCOL_SPC_SMPTE170M, "AVCOL_SPC_SMPTE170M");
_Static_assert(MP_AVCOL_SPC_SMPTE240M == AVCOL_SPC_SMPTE240M, "AVCOL_SPC_SMPTE240M");
_Static_assert(MP_AVCOL_SPC_BT2020_NCL == AVCOL_SPC_BT2020_NCL, "AVCOL_SPC_BT2020_NCL");
_Static_assert(MP_AVCOL_TRC_BT709 == AVCOL_TRC_BT709, "AVCOL_TRC_BT709");
_Static_assert(MP_AVCOL_TRC_GAMMA22 == AVCOL_TRC_GAMMA22, "AVCOL_TRC_GAMMA22");
_Static_assert(MP_AVCOL_TRC_GAMMA28 == AVCOL_TRC_GAMMA28, "AVCOL_TRC_GAMMA28");
_Static_assert(MP_AVCOL_TRC_SMPTE170M == AVCOL_TRC_SMPTE170M, "AVCOL_TRC_SMPTE170M");
_Static_assert(MP_AVCOL_TRC_SMPTE240M == AVCOL_TRC_SMPTE240M, "AVCOL_TRC_SMPTE240M");
_Static_assert(MP_AVCOL_TRC_IEC61966_2_1 == AVCOL_TRC_IEC61966_2_1, "AVCOL_TRC_IEC61966_2_1");
_Static_assert(MP_AVCOL_TRC_SMPTE2084 == AVCOL_TRC_SMPTE2084, "AVCOL_TRC_SMPTE2084");
_Static_assert(MP_AVCOL_TRC_ARIB_STD_B67 == AVCOL_TRC_ARIB_STD_B67, "AVCOL_TRC_ARIB_STD_B67");
_Static_assert(MP_AVCOL_PRI_BT2020 == AVCOL_PRI_BT2020, "AVCOL_PRI_BT2020");
_Static_assert(MP_AVCOL_RANGE_JPEG == AVCOL_RANGE_JPEG, "AVCOL_RANGE_JPEG");
_Static_assert(MP_SWS_CS_ITU709 == SWS_CS_ITU709, "SWS_CS_ITU709");
_Static_assert(MP_SWS_CS_FCC == SWS_CS_FCC, "SWS_CS_FCC");
_Static_assert(MP_SWS_CS_ITU624 == SWS_CS_ITU624, "SWS_CS_ITU624");
_Static_assert(MP_SWS_CS_SMPTE170M == SWS_CS_SMPTE170M, "SWS_CS_SMPTE170M");
_Static_assert(MP_SWS_CS_SMPTE240M == SWS_CS_SMPTE240M, "SWS_CS_SMPTE240M");
_Static_assert(MP_SWS_CS_BT2020 == SWS_CS_BT2020, "SWS_CS_BT2020");
/* mp_clock_duration() and _frames() count in microseconds. */
_Static_assert(AV_TIME_BASE == 1000000, "AV_TIME_BASE");

void mp_media_free_packet(struct mp_media *media, AVPacket *pkt)
{
	av_packet_unref(pkt);
	da_push_back(media->packet_pool, &pkt);
}

/* The packet read (media-glue.h) calls the media through these, with the
 * packet on the caller's stack. */
struct mp_packet_ctx {
	mp_media_t *m;
	AVPacket *pkt;
};

static bool packet_pool_take(void *opaque)
{
	struct mp_packet_ctx *c = opaque;
	AVPacket **const cached = da_end(c->m->packet_pool);
	if (!cached)
		return false;
	c->pkt = *cached;
	da_pop_back(c->m->packet_pool);
	return true;
}

static void packet_alloc(void *opaque)
{
	struct mp_packet_ctx *c = opaque;
	c->pkt = av_packet_alloc();
}

static int packet_read(void *opaque)
{
	struct mp_packet_ctx *c = opaque;
	return av_read_frame(c->m->fmt, c->pkt);
}

static void packet_log_read_failed(void *opaque, int err)
{
	UNUSED_PARAMETER(opaque);
	blog(LOG_WARNING, "MP: av_read_frame failed: %s (%d)", av_err2str(err), err);
}

static void packet_pool_put(void *opaque)
{
	struct mp_packet_ctx *c = opaque;
	mp_media_free_packet(c->m, c->pkt);
}

static struct mp_packet_streams packet_streams(void *opaque)
{
	struct mp_packet_ctx *c = opaque;
	mp_media_t *m = c->m;
	return (struct mp_packet_streams){
		.has_audio = m->has_audio,
		.audio_index = m->has_audio ? m->a.stream->index : -1,
		.has_video = m->has_video,
		.video_index = m->has_video ? m->v.stream->index : -1,
	};
}

static struct mp_packet_read packet_packet(void *opaque)
{
	struct mp_packet_ctx *c = opaque;
	return (struct mp_packet_read){.stream_index = c->pkt->stream_index, .size = c->pkt->size};
}

static void packet_push_audio(void *opaque)
{
	struct mp_packet_ctx *c = opaque;
	mp_decode_push_packet(&c->m->a, c->pkt);
}

static void packet_push_video(void *opaque)
{
	struct mp_packet_ctx *c = opaque;
	mp_decode_push_packet(&c->m->v, c->pkt);
}

static int mp_media_next_packet(mp_media_t *media)
{
	struct mp_packet_ctx c = {.m = media};
	const struct mp_packet_host host = {
		.opaque = &c,
		.pool_take = packet_pool_take,
		.alloc = packet_alloc,
		.read = packet_read,
		.log_read_failed = packet_log_read_failed,
		.pool_put = packet_pool_put,
		.streams = packet_streams,
		.packet = packet_packet,
		.push_audio = packet_push_audio,
		.push_video = packet_push_video,
	};
	return mp_glue_next_packet(&host);
}

static inline bool mp_media_ready_to_start(mp_media_t *m)
{
	return mp_clock_ready(m->has_video, m->v.eof, m->v.frame_ready, m->has_audio, m->a.eof, m->a.frame_ready);
}

static inline bool mp_decode_frame(struct mp_decode *d)
{
	return d->frame_ready || mp_decode_next(d);
}

#define FIXED_1_0 (1 << 16)

static void mp_media_free_scaling(mp_media_t *m)
{
	sws_freeContext(m->swscale);
	m->swscale = NULL;
	av_freep(&m->scale_pic[0]);
	m->scale_ready = false;
}

/* An exact seek drops the frames before its target (clock.c). */
static inline void mp_media_drop_before_seek_target(mp_media_t *m, struct mp_decode *d)
{
	if (mp_clock_before_seek_target(d->frame_ready, d->next_pts, m->seek_target_ns))
		d->frame_ready = false;
}

/* The scaler check (media-glue.h) calls the media through these. */
static struct mp_scale_facts scale_facts(void *opaque)
{
	mp_media_t *m = opaque;
	const AVFrame *f = m->v.frame;

	m->scale_format = closest_format(f->format);

	return (struct mp_scale_facts){
		.scale_format = m->scale_format,
		.frame =
			{
				.format = f->format,
				.width = f->width,
				.height = f->height,
				.space = mp_format_sws_colorspace((int)f->colorspace),
				.range = mp_format_sws_range((int)f->color_range),
			},
		.has_scaler = m->swscale != NULL,
		.scaler =
			{
				.format = m->scale_src_format,
				.width = m->scale_src_width,
				.height = m->scale_src_height,
				.space = m->scale_space,
				.range = m->scale_range,
			},
	};
}

static void scale_free_scaler(void *opaque)
{
	mp_media_free_scaling(opaque);
}

static void scale_set_details(void *opaque, int space, int range)
{
	mp_media_t *m = opaque;
	const int *coeff = sws_getCoefficients(space);
	sws_setColorspaceDetails(m->swscale, coeff, range, coeff, range, 0, FIXED_1_0, FIXED_1_0);
}

static void scale_keep_color(void *opaque, int space, int range)
{
	mp_media_t *m = opaque;
	m->scale_space = space;
	m->scale_range = range;
	m->scale_ready = false;
}

static bool scale_get_scaler(void *opaque)
{
	mp_media_t *m = opaque;
	const AVFrame *f = m->v.frame;
	m->swscale = sws_getCachedContext(NULL, f->width, f->height, f->format, f->width, f->height, m->scale_format,
					  SWS_POINT, NULL, NULL, NULL);
	return m->swscale != NULL;
}

static void scale_log_no_scaler(void *opaque)
{
	UNUSED_PARAMETER(opaque);
	blog(LOG_WARNING, "MP: Failed to initialize scaler");
}

static bool scale_alloc_picture(void *opaque)
{
	mp_media_t *m = opaque;
	const AVFrame *f = m->v.frame;
	return av_image_alloc(m->scale_pic, m->scale_linesizes, f->width, f->height, m->scale_format, 32) >= 0;
}

static void scale_log_no_picture(void *opaque)
{
	UNUSED_PARAMETER(opaque);
	blog(LOG_WARNING, "MP: Failed to create scale pic data");
}

static void scale_keep_source(void *opaque, const struct mp_format_scale_src *src)
{
	mp_media_t *m = opaque;
	m->scale_src_format = src->format;
	m->scale_src_width = src->width;
	m->scale_src_height = src->height;
	m->scale_space = src->space;
	m->scale_range = src->range;
	m->scale_ready = false;
}

static bool mp_media_check_scaling(mp_media_t *m)
{
	const struct mp_scale_host host = {
		.opaque = m,
		.facts = scale_facts,
		.free_scaler = scale_free_scaler,
		.set_details = scale_set_details,
		.keep_color = scale_keep_color,
		.get_scaler = scale_get_scaler,
		.log_no_scaler = scale_log_no_scaler,
		.alloc_picture = scale_alloc_picture,
		.log_no_picture = scale_log_no_picture,
		.keep_source = scale_keep_source,
	};
	return mp_glue_check_scaling(&host);
}

static bool mp_media_scale_frame(mp_media_t *m)
{
	const AVFrame *f = m->v.frame;
	if (!m->swscale || m->scale_ready)
		return true;
	if (!f->width || !f->height)
		return false;

	int ret = sws_scale(m->swscale, (const uint8_t *const *)f->data, f->linesize, 0, f->height, m->scale_pic,
			    m->scale_linesizes);
	if (ret < 0)
		return false;

	m->scale_ready = true;
	return true;
}

/* The frame pump (frame-pump.h) calls the media through these. */
static struct mp_frame_facts pump_facts(void *opaque)
{
	mp_media_t *m = opaque;
	struct mp_frame_facts facts = {
		.has_video = m->has_video,
		.has_audio = m->has_audio,
		.is_local_file = m->is_local_file,
		.has_video_cb = m->v_cb || m->v_preload_cb || m->v_seek_cb,
	};
	return facts;
}

static bool pump_seeking_paused(void *opaque)
{
	mp_media_t *m = opaque;
	return m->seek_next_ts && m->ctl.pause;
}

static bool pump_ready(void *opaque)
{
	return mp_media_ready_to_start(opaque);
}

static bool pump_eof(void *opaque)
{
	mp_media_t *m = opaque;
	return m->eof;
}

static void pump_set_eof(void *opaque)
{
	mp_media_t *m = opaque;
	m->eof = true;
}

static enum mp_frame_packet pump_next_packet(void *opaque)
{
	int ret = mp_media_next_packet(opaque);
	if (ret == AVERROR_EOF || ret == AVERROR_EXIT)
		return MP_FRAME_PACKET_END;
	return ret < 0 ? MP_FRAME_PACKET_ERROR : MP_FRAME_PACKET_READ;
}

static void pump_clear_frame(void *opaque)
{
	mp_media_t *m = opaque;
	m->obsframe.data[0] = NULL;
}

static bool pump_video_ready(void *opaque)
{
	mp_media_t *m = opaque;
	return m->v.frame_ready;
}

static void pump_clear_scaled(void *opaque)
{
	mp_media_t *m = opaque;
	m->scale_ready = false;
}

static bool pump_decode_video(void *opaque)
{
	mp_media_t *m = opaque;
	return mp_decode_frame(&m->v);
}

static bool pump_decode_audio(void *opaque)
{
	mp_media_t *m = opaque;
	return mp_decode_frame(&m->a);
}

static bool pump_seek_exact(void *opaque)
{
	mp_media_t *m = opaque;
	return m->seek_exact;
}

static void pump_drop_video(void *opaque)
{
	mp_media_t *m = opaque;
	mp_media_drop_before_seek_target(m, &m->v);
}

static void pump_drop_audio(void *opaque)
{
	mp_media_t *m = opaque;
	mp_media_drop_before_seek_target(m, &m->a);
}

static void pump_clear_seek_exact(void *opaque)
{
	mp_media_t *m = opaque;
	m->seek_exact = false;
}

static bool pump_check_scaling(void *opaque)
{
	return mp_media_check_scaling(opaque);
}

static bool pump_scale_pending(void *opaque)
{
	mp_media_t *m = opaque;
	return m->swscale && !m->scale_ready;
}

static bool pump_keyed(void *opaque)
{
	mp_media_t *m = opaque;
	return m->v.got_first_keyframe || mp_decode_is_keyframe(&m->v, m->v.frame);
}

static void pump_scale(void *opaque)
{
	(void)mp_media_scale_frame(opaque);
}

bool mp_media_prepare_frames(mp_media_t *m);
bool mp_media_prepare_frames(mp_media_t *m)
{
	const struct mp_frame_host host = {
		.opaque = m,
		.facts = pump_facts,
		.seeking_paused = pump_seeking_paused,
		.ready = pump_ready,
		.eof = pump_eof,
		.set_eof = pump_set_eof,
		.next_packet = pump_next_packet,
		.clear_frame = pump_clear_frame,
		.video_ready = pump_video_ready,
		.clear_scaled = pump_clear_scaled,
		.decode_video = pump_decode_video,
		.decode_audio = pump_decode_audio,
		.seek_exact = pump_seek_exact,
		.drop_video = pump_drop_video,
		.drop_audio = pump_drop_audio,
		.clear_seek_exact = pump_clear_seek_exact,
		.check_scaling = pump_check_scaling,
		.scale_pending = pump_scale_pending,
		.keyed = pump_keyed,
		.scale = pump_scale,
	};
	return mp_frame_pump_prepare(&host);
}

static inline int64_t mp_media_get_next_min_pts(mp_media_t *m)
{
	return mp_clock_min_pts(m->has_video && m->v.frame_ready, m->v.frame_pts, m->has_audio && m->a.frame_ready,
				m->a.frame_pts);
}

static inline int64_t mp_media_get_base_pts(mp_media_t *m)
{
	return mp_clock_base_pts(os_atomic_load_bool(&m->has_video), m->v.next_pts, os_atomic_load_bool(&m->has_audio),
				 m->a.next_pts);
}

static inline struct mp_build_clock mp_media_build_clock(mp_media_t *m)
{
	return (struct mp_build_clock){
		.full_decode = m->full_decode,
		.next_pts_ns = m->next_pts_ns,
		.base_ts = m->base_ts,
		.start_ts = m->start_ts,
		.play_sys_ts = m->play_sys_ts,
		.base_sys_ts = base_sys_ts,
	};
}

/* The frame build (frame-build.h) calls the media through these. */
static struct mp_build_audio_facts build_audio_facts(void *opaque)
{
	mp_media_t *m = opaque;

	return (struct mp_build_audio_facts){
		.clock = mp_media_build_clock(m),
		.frame_ready = m->a.frame_ready,
		.frame_pts = m->a.frame_pts,
		.has_cb = m->a_cb != NULL,
		.speed = m->speed,
	};
}

static struct mp_build_audio_frame build_audio_frame(void *opaque)
{
	mp_media_t *m = opaque;
	const AVFrame *f = m->a.frame;
	struct mp_build_audio_frame frame = {
		.sample_rate = f->sample_rate,
		.channels = f->ch_layout.nb_channels,
		.format = f->format,
		.nb_samples = f->nb_samples,
	};

	for (size_t i = 0; i < MAX_AV_PLANES; i++)
		frame.data[i] = f->data[i];
	return frame;
}

static void build_audio_clear_ready(void *opaque)
{
	mp_media_t *m = opaque;
	m->a.frame_ready = false;
}

static void build_audio_send(void *opaque, const struct mp_build_audio *a)
{
	mp_media_t *m = opaque;
	struct obs_source_audio audio = {0};

	for (size_t i = 0; i < MAX_AV_PLANES; i++)
		audio.data[i] = a->data[i];
	audio.frames = a->frames;
	audio.speakers = a->speakers;
	audio.format = a->format;
	audio.samples_per_sec = a->samples_per_sec;
	audio.timestamp = a->timestamp;

	m->a_cb(m->opaque, &audio);
}

void mp_media_next_audio(mp_media_t *m);
void mp_media_next_audio(mp_media_t *m)
{
	const struct mp_build_audio_host host = {
		.opaque = m,
		.facts = build_audio_facts,
		.clear_ready = build_audio_clear_ready,
		.frame = build_audio_frame,
		.send = build_audio_send,
	};

	mp_frame_build_audio(&host);
}

static struct mp_build_video_facts build_video_facts(void *opaque)
{
	mp_media_t *m = opaque;
	const struct mp_decode *d = &m->v;

	return (struct mp_build_video_facts){
		.clock = mp_media_build_clock(m),
		.frame_ready = d->frame_ready,
		.frame_pts = d->frame_pts,
		.output_pts = m->v_output_pts,
		.has_cb = m->v_cb != NULL,
		.has_seek_cb = m->v_seek_cb != NULL,
		.request_preload = m->request_preload,
		.seek_next_ts = m->seek_next_ts,
		.has_scaler = m->swscale != NULL,
		.is_local_file = m->is_local_file,
		.is_linear_alpha = m->is_linear_alpha,
		.got_first_keyframe = d->got_first_keyframe,
		.force_range = m->force_range,
		.scale_format = (int)m->scale_format,
		.cur_format = m->obsframe.format,
		.cur_space = m->cur_space,
		.cur_range = m->cur_range,
		.max_luminance = d->max_luminance,
	};
}

static struct mp_build_video_frame build_video_frame(void *opaque)
{
	mp_media_t *m = opaque;
	const AVFrame *f = m->v.frame;
	struct mp_build_video_frame frame = {
		.width = f->width,
		.height = f->height,
		.colorspace = (int)f->colorspace,
		.color_trc = (int)f->color_trc,
		.color_primaries = (int)f->color_primaries,
		.color_range = (int)f->color_range,
	};

	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		frame.planes.data[i] = f->data[i];
		frame.planes.linesize[i] = f->linesize[i];
	}
	return frame;
}

static void build_video_clear_ready(void *opaque)
{
	mp_media_t *m = opaque;
	m->v.frame_ready = false;
}

static void build_video_set_output(void *opaque, int64_t interval, int64_t pts)
{
	mp_media_t *m = opaque;
	m->v_output_interval = interval;
	m->v_output_pts = pts;
}

static void build_video_clear_scaled(void *opaque)
{
	mp_media_t *m = opaque;
	m->scale_ready = false;
}

static void build_video_log_zero_size(void *opaque, int width, int height)
{
	mp_media_t *m = opaque;
	blog(LOG_ERROR, "MP: media frame width or height are zero ('%s': %" PRIu32 "x%" PRIu32 ")", m->path,
	     (uint32_t)width, (uint32_t)height);
}

static bool build_video_scale(void *opaque)
{
	return mp_media_scale_frame(opaque);
}

static struct mp_build_src_planes build_video_scaled(void *opaque)
{
	mp_media_t *m = opaque;
	struct mp_build_src_planes planes = {0};

	for (size_t i = 0; i < 4; i++) {
		planes.data[i] = m->scale_pic[i];
		planes.linesize[i] = m->scale_linesizes[i];
	}
	return planes;
}

static void build_video_set_planes(void *opaque, const struct mp_build_planes *planes, size_t count)
{
	mp_media_t *m = opaque;
	struct obs_source_frame *frame = &m->obsframe;

	for (size_t i = 0; i < count; i++) {
		frame->data[i] = planes->data[i];
		frame->linesize[i] = planes->linesize[i];
	}
}

static bool build_video_set_color(void *opaque, enum video_format format, enum video_colorspace space,
				  enum video_range_type range)
{
	mp_media_t *m = opaque;
	struct obs_source_frame *frame = &m->obsframe;
	bool success;

	frame->format = format;
	frame->full_range = range == VIDEO_RANGE_FULL;

	success = video_format_get_parameters_for_format(space, range, format, frame->color_matrix,
							 frame->color_range_min, frame->color_range_max);

	m->cur_space = space;
	m->cur_range = range;
	return success;
}

static void build_video_clear_format(void *opaque)
{
	mp_media_t *m = opaque;
	m->obsframe.format = VIDEO_FORMAT_NONE;
}

static void build_video_set_fields(void *opaque, const struct mp_build_fields *fields)
{
	mp_media_t *m = opaque;
	struct obs_source_frame *frame = &m->obsframe;

	frame->timestamp = fields->timestamp;
	frame->width = fields->width;
	frame->height = fields->height;
	frame->max_luminance = fields->max_luminance;
	frame->flip = fields->flip;
	frame->flags = fields->linear_alpha ? OBS_SOURCE_FRAME_LINEAR_ALPHA : 0;
	frame->trc = (uint8_t)fields->trc;
}

static bool build_video_is_keyframe(void *opaque)
{
	mp_media_t *m = opaque;
	return mp_decode_is_keyframe(&m->v, m->v.frame);
}

static void build_video_set_keyed(void *opaque)
{
	mp_media_t *m = opaque;
	m->v.got_first_keyframe = true;
}

static void build_video_send(void *opaque, enum mp_build_target target)
{
	mp_media_t *m = opaque;

	switch (target) {
	case MP_BUILD_TARGET_SEEK:
		m->v_seek_cb(m->opaque, &m->obsframe);
		break;
	case MP_BUILD_TARGET_PRELOAD:
		m->v_preload_cb(m->opaque, &m->obsframe);
		break;
	case MP_BUILD_TARGET_PLAY:
	default:
		m->v_cb(m->opaque, &m->obsframe);
		break;
	}
}

void mp_media_next_video(mp_media_t *m, bool preload);
void mp_media_next_video(mp_media_t *m, bool preload)
{
	const struct mp_build_video_host host = {
		.opaque = m,
		.facts = build_video_facts,
		.clear_ready = build_video_clear_ready,
		.frame = build_video_frame,
		.set_output = build_video_set_output,
		.clear_scaled = build_video_clear_scaled,
		.log_zero_size = build_video_log_zero_size,
		.scale = build_video_scale,
		.scaled = build_video_scaled,
		.set_planes = build_video_set_planes,
		.set_color = build_video_set_color,
		.clear_format = build_video_clear_format,
		.set_fields = build_video_set_fields,
		.is_keyframe = build_video_is_keyframe,
		.set_keyed = build_video_set_keyed,
		.send = build_video_send,
	};

	mp_frame_build_video(&host, preload);
}

static void mp_media_calc_next_ns(mp_media_t *m)
{
	int64_t min_next_ns = mp_media_get_next_min_pts(m);

	m->next_ns += mp_clock_advance(min_next_ns, m->next_pts_ns, m->seek_next_ts);
	m->seek_next_ts = false;
	m->next_pts_ns = min_next_ns;
}

/* The seek (open-seek.h) calls the media through these. */
static struct mp_seek_facts seek_facts(void *opaque)
{
	mp_media_t *m = opaque;

	return (struct mp_seek_facts){
		.has_duration = m->fmt->duration != AV_NOPTS_VALUE,
		.is_local_file = m->is_local_file,
		.has_video = m->has_video,
		.has_audio = m->has_audio,
		.seek_next_ts = m->seek_next_ts,
		.paused = m->ctl.pause,
		.has_preload_cb = m->v_preload_cb != NULL,
	};
}

static int seek_frame(void *opaque, int64_t pos, bool backward)
{
	mp_media_t *m = opaque;
	AVStream *stream = m->fmt->streams[0];
	int seek_flags = backward ? AVSEEK_FLAG_BACKWARD : AVSEEK_FLAG_FRAME;
	int64_t seek_target = backward ? av_rescale_q(pos, AV_TIME_BASE_Q, stream->time_base) : pos;

	return av_seek_frame(m->fmt, 0, seek_target, seek_flags);
}

static void seek_log_failed(void *opaque, int err)
{
	UNUSED_PARAMETER(opaque);
	blog(LOG_WARNING, "MP: Failed to seek: %s", av_err2str(err));
}

static void seek_clear_eof(void *opaque)
{
	mp_media_t *m = opaque;
	m->eof = false;
}

static void seek_set_target(void *opaque, bool exact, int64_t pos)
{
	mp_media_t *m = opaque;

	/* Decoded pts are in nanoseconds and scaled by the speed. */
	m->seek_exact = exact;
	m->seek_target_ns = av_rescale_q(pos * 1000, (AVRational){1, m->speed}, (AVRational){1, 100});
}

static void seek_flush_video(void *opaque)
{
	mp_media_t *m = opaque;
	mp_decode_flush(&m->v);
}

static void seek_clear_scaled(void *opaque)
{
	mp_media_t *m = opaque;
	m->scale_ready = false;
}

static bool seek_prepare(void *opaque)
{
	return mp_media_prepare_frames(opaque);
}

static void seek_preload(void *opaque)
{
	mp_media_next_video(opaque, true);
}

static void seek_flush_audio(void *opaque)
{
	mp_media_t *m = opaque;
	mp_decode_flush(&m->a);
}

/* pos is in microseconds. exact: play from pos itself, not from the keyframe
 * before it (a seek the user asked for, not a restart). */
static void seek_to(mp_media_t *m, int64_t pos, bool exact)
{
	const struct mp_seek_host host = {
		.opaque = m,
		.facts = seek_facts,
		.seek_frame = seek_frame,
		.log_seek_failed = seek_log_failed,
		.clear_eof = seek_clear_eof,
		.set_target = seek_set_target,
		.flush_video = seek_flush_video,
		.clear_scaled = seek_clear_scaled,
		.prepare = seek_prepare,
		.preload = seek_preload,
		.flush_audio = seek_flush_audio,
	};

	mp_open_seek_seek(&host, pos, exact);
}

/* The reset's steps (media-thread.h): mp_media_thread_reset() calls them in
 * order, between the seek, the first frames and the callbacks. */
static int64_t mp_media_begin_reset(mp_media_t *m)
{
	int64_t next_ts = mp_media_get_base_pts(m);
	int64_t offset = next_ts - m->next_pts_ns;

	m->eof = false;
	m->base_ts = mp_clock_loop_base(m->base_ts, next_ts, m->start_ts);
	m->seek_next_ts = false;
	return offset;
}

static void mp_media_restart_clock(mp_media_t *m, bool active, int64_t offset)
{
	if (active) {
		if (!m->play_sys_ts)
			m->play_sys_ts = (int64_t)os_gettime_ns();
		m->start_ts = m->next_pts_ns = mp_media_get_next_min_pts(m);
		m->next_ns = mp_clock_shift(m->next_ns, offset);
	} else {
		m->start_ts = m->next_pts_ns = mp_media_get_next_min_pts(m);
		m->play_sys_ts = (int64_t)os_gettime_ns();
		m->next_ns = 0;
	}
}

/* A request (play, stop, seek, ...) wakes the thread at once, also out of
 * the sleep until the next frame, so it does not wait up to 200 ms (#6564). */
static inline void mp_media_wake(mp_media_t *m)
{
	os_sem_post(m->sem);
	if (m->wake)
		os_event_signal(m->wake);
}

/* Wait until the next frames are due (clock.c). A local file that fell
 * behind its clock goes on from now instead of catching up (#7602). */
static inline bool mp_media_sleep(mp_media_t *m)
{
	struct mp_clock_wait wait = mp_clock_wait(m->is_local_file, os_gettime_ns(), m->next_ns, m->play_sys_ts);
	bool timeout = wait.timeout;

	m->next_ns = wait.next_ns;
	m->play_sys_ts = wait.play_sys_ts;
	if (wait.wait_ms && os_event_timedwait(m->wake, wait.wait_ms) == 0)
		timeout = true;

	return timeout;
}

/* The hold of the last frame (media-thread.h): its duration, and for video
 * the libobs frame interval that shows it. */
static bool mp_media_hold(mp_media_t *m)
{
	int64_t hold = mp_clock_hold(mp_media_get_base_pts(m), m->next_pts_ns, m->has_video, m->v_output_interval,
				     m->has_video ? obs_get_frame_interval_ns() : 0);

	if (!hold)
		return false;

	m->next_ns += (uint64_t)hold;
	m->next_pts_ns += hold;
	return true;
}

/* The interrupt throttle (media-glue.h) calls the media through these. */
static uint64_t interrupt_now(void *opaque)
{
	UNUSED_PARAMETER(opaque);
	return os_gettime_ns();
}

static uint64_t interrupt_last_poll(void *opaque)
{
	mp_media_t *m = opaque;
	return m->interrupt_poll_ts;
}

static bool interrupt_interrupted(void *opaque)
{
	mp_media_t *m = opaque;
	pthread_mutex_lock(&m->mutex);
	bool stop = mp_control_interrupted(&m->ctl);
	pthread_mutex_unlock(&m->mutex);
	return stop;
}

static void interrupt_set_last_poll(void *opaque, uint64_t ts)
{
	mp_media_t *m = opaque;
	m->interrupt_poll_ts = ts;
}

static int interrupt_callback(void *data)
{
	const struct mp_interrupt_host host = {
		.opaque = data,
		.now = interrupt_now,
		.last_poll = interrupt_last_poll,
		.interrupted = interrupt_interrupted,
		.set_last_poll = interrupt_set_last_poll,
	};
	return mp_glue_interrupt(&host);
}

static void reset_ts(mp_media_t *m)
{
	m->base_ts = mp_clock_loop_base(m->base_ts, mp_media_get_base_pts(m), 0);
	m->play_sys_ts = (int64_t)os_gettime_ns();
	m->start_ts = m->next_pts_ns = mp_media_get_next_min_pts(m);
	m->next_ns = 0;
}

/* The duration measurement (media-glue.h) calls the media through these,
 * with the file it opens again and its packet on the caller's stack. */
struct mp_measure_ctx {
	mp_media_t *m;
	AVFormatContext *fmt;
	AVPacket *pkt;
};

static struct mp_measure_facts measure_facts(void *opaque)
{
	struct mp_measure_ctx *c = opaque;
	mp_media_t *m = c->m;
	AVRational rate = m->has_video ? m->v.stream->avg_frame_rate : (AVRational){0, 1};
	return (struct mp_measure_facts){
		.video_index = m->has_video ? m->v.stream->index : -1,
		.audio_index = m->has_audio ? m->a.stream->index : -1,
		.rate_num = rate.num,
		.rate_den = rate.den,
		.start_time = m->start_time,
	};
}

static bool measure_open(void *opaque)
{
	struct mp_measure_ctx *c = opaque;
	c->fmt = avformat_alloc_context();
	if (!c->fmt)
		return false;
	c->fmt->interrupt_callback.callback = interrupt_callback;
	c->fmt->interrupt_callback.opaque = c->m;

	return avformat_open_input(&c->fmt, c->m->path, c->m->fmt->iformat, NULL) >= 0;
}

static bool measure_alloc_packet(void *opaque)
{
	struct mp_measure_ctx *c = opaque;
	c->pkt = av_packet_alloc();
	return c->pkt != NULL;
}

static bool measure_read(void *opaque)
{
	struct mp_measure_ctx *c = opaque;
	return av_read_frame(c->fmt, c->pkt) >= 0;
}

static struct mp_measure_packet measure_packet(void *opaque)
{
	struct mp_measure_ctx *c = opaque;
	return (struct mp_measure_packet){
		.stream_index = c->pkt->stream_index,
		.nb_streams = (int)c->fmt->nb_streams,
		.pts = c->pkt->pts,
		.dts = c->pkt->dts,
		.duration = c->pkt->duration,
	};
}

static int64_t measure_frame_ticks(void *opaque, int index)
{
	struct mp_measure_ctx *c = opaque;
	AVRational rate = c->m->v.stream->avg_frame_rate;
	return av_rescale_q(1, av_inv_q(rate), c->fmt->streams[index]->time_base);
}

static int64_t measure_to_us(void *opaque, int index, int64_t ts)
{
	struct mp_measure_ctx *c = opaque;
	return av_rescale_q(ts, c->fmt->streams[index]->time_base, AV_TIME_BASE_Q);
}

static void measure_unref(void *opaque)
{
	struct mp_measure_ctx *c = opaque;
	av_packet_unref(c->pkt);
}

static int64_t measure_position(void *opaque)
{
	struct mp_measure_ctx *c = opaque;
	return avio_tell(c->fmt->pb);
}

static void measure_close(void *opaque)
{
	struct mp_measure_ctx *c = opaque;
	av_packet_free(&c->pkt);
	avformat_close_input(&c->fmt);
}

static int64_t measure_lock_measured(void *opaque)
{
	struct mp_measure_ctx *c = opaque;
	pthread_mutex_lock(&c->m->mutex);
	return c->m->measured_duration;
}

static void measure_store_unlock(void *opaque, int64_t duration, int64_t frames)
{
	struct mp_measure_ctx *c = opaque;
	c->m->measured_duration = duration;
	c->m->measured_frames = frames;
	pthread_mutex_unlock(&c->m->mutex);
}

static void mp_media_measure_duration(mp_media_t *m)
{
	struct mp_measure_ctx c = {.m = m};
	const struct mp_measure_host host = {
		.opaque = &c,
		.facts = measure_facts,
		.open = measure_open,
		.alloc_packet = measure_alloc_packet,
		.read = measure_read,
		.packet = measure_packet,
		.frame_ticks = measure_frame_ticks,
		.to_us = measure_to_us,
		.unref = measure_unref,
		.position = measure_position,
		.close = measure_close,
		.lock_measured = measure_lock_measured,
		.store_unlock = measure_store_unlock,
	};
	mp_glue_measure_duration(&host);
}

/* The open (open-seek.h) calls the media through these, with what it opens
 * on the caller's stack. */
struct mp_open_ctx {
	mp_media_t *m;
	const AVInputFormat *format;
	AVDictionary *opts;
	AVFormatContext *fmt;
};

static struct mp_open_facts open_facts(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	mp_media_t *m = c->m;

	return (struct mp_open_facts){
		.has_format_name = m->format_name && *m->format_name,
		.has_ffmpeg_options = m->ffmpeg_options != NULL,
		.measure_duration = m->measure_duration,
		.options = mp_open_options(m->path, m->is_local_file, m->buffering),
	};
}

static bool open_find_format(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	c->format = av_find_input_format(c->m->format_name);
	return c->format != NULL;
}

static void open_log_no_format(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	blog(LOG_INFO,
	     "MP: Unable to find input format for "
	     "'%s'",
	     c->m->path);
}

static void open_set_buffer_size(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	av_dict_set_int(&c->opts, "buffer_size", c->m->buffering, 0);
}

static int open_parse_options(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	return av_dict_parse_string(&c->opts, c->m->ffmpeg_options, "=", " ", 0);
}

static void open_log_bad_options(void *opaque, int err)
{
	struct mp_open_ctx *c = opaque;
	blog(LOG_WARNING, "Failed to parse FFmpeg options: %s\n%s", av_err2str(err), c->m->ffmpeg_options);
}

static void open_alloc_context(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	c->fmt = avformat_alloc_context();
}

static void open_set_no_buffer(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	c->fmt->flags |= AVFMT_FLAG_NOBUFFER;
}

#define MP_LIVE_PROBESIZE (512 * 1024)
#define MP_LIVE_ANALYZE_DURATION_US 500000

static void open_set_live_probe(void *opaque)
{
	struct mp_open_ctx *c = opaque;

	/* Cap FFmpeg's default 5 MB / 5 s probe window on unbuffered live
	 * streams while keeping any explicit overrides from ffmpeg_options (#6564). */
	av_dict_set_int(&c->opts, "probesize", MP_LIVE_PROBESIZE, AV_DICT_DONT_OVERWRITE);
	av_dict_set_int(&c->opts, "analyzeduration", MP_LIVE_ANALYZE_DURATION_US, AV_DICT_DONT_OVERWRITE);
}

static void open_set_network(void *opaque)
{
	struct mp_open_ctx *c = opaque;

	mp_media_set_network_timeouts(&c->opts, c->m->path);
	c->fmt->interrupt_callback.callback = interrupt_callback;
	c->fmt->interrupt_callback.opaque = c->m;
}

static int open_input(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	int ret = avformat_open_input(&c->fmt, c->m->path, c->format, c->opts ? &c->opts : NULL);

	av_dict_free(&c->opts);
	return ret;
}

static bool open_reconnecting(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	mp_media_t *m = c->m;

	pthread_mutex_lock(&m->mutex);
	bool reconnecting = m->ctl.reconnecting;
	pthread_mutex_unlock(&m->mutex);
	return reconnecting;
}

static void open_log_failed(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	blog(LOG_WARNING, "MP: Failed to open media: '%s'", c->m->path);
}

static bool open_find_stream_info(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	return avformat_find_stream_info(c->fmt, NULL) >= 0;
}

static void open_log_no_stream_info(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	blog(LOG_WARNING, "MP: Failed to find stream info for '%s'", c->m->path);
}

static void open_close_input(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	avformat_close_input(&c->fmt);
}

static void open_publish(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	mp_media_t *m = c->m;
	AVFormatContext *fmt = c->fmt;
	int v_stream = av_find_best_stream(fmt, AVMEDIA_TYPE_VIDEO, -1, -1, NULL, 0);

	pthread_mutex_lock(&m->mutex);
	m->fmt = fmt;
	m->start_time = fmt->start_time != AV_NOPTS_VALUE ? fmt->start_time : 0;
	m->header_duration = fmt->duration != AV_NOPTS_VALUE ? fmt->duration : 0;
	m->header_video_stream = v_stream;
	m->header_nb_frames = v_stream >= 0 ? fmt->streams[v_stream]->nb_frames : 0;
	m->header_frame_rate = v_stream >= 0 ? fmt->streams[v_stream]->avg_frame_rate : (AVRational){0, 1};
	m->ctl.reconnecting = false;
	pthread_mutex_unlock(&m->mutex);
}

static bool open_init_video(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	bool has_video = mp_decode_init(c->m, AVMEDIA_TYPE_VIDEO, c->m->hw);

	os_atomic_store_bool(&c->m->has_video, has_video);
	return has_video;
}

static bool open_init_audio(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	bool has_audio = mp_decode_init(c->m, AVMEDIA_TYPE_AUDIO, c->m->hw);

	os_atomic_store_bool(&c->m->has_audio, has_audio);
	return has_audio;
}

static void open_log_no_streams(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	blog(LOG_WARNING,
	     "MP: Could not initialize audio or video: "
	     "'%s'",
	     c->m->path);
}

static void open_measure_duration(void *opaque)
{
	struct mp_open_ctx *c = opaque;
	mp_media_measure_duration(c->m);
}

bool mp_media_init2(mp_media_t *m);
bool mp_media_init2(mp_media_t *m)
{
	struct mp_open_ctx ctx = {.m = m};
	const struct mp_open_host host = {
		.opaque = &ctx,
		.facts = open_facts,
		.find_format = open_find_format,
		.log_no_format = open_log_no_format,
		.set_buffer_size = open_set_buffer_size,
		.parse_options = open_parse_options,
		.log_bad_options = open_log_bad_options,
		.alloc_context = open_alloc_context,
		.set_no_buffer = open_set_no_buffer,
		.set_live_probe = open_set_live_probe,
		.set_network = open_set_network,
		.open_input = open_input,
		.reconnecting = open_reconnecting,
		.log_open_failed = open_log_failed,
		.find_stream_info = open_find_stream_info,
		.log_no_stream_info = open_log_no_stream_info,
		.close_input = open_close_input,
		.publish = open_publish,
		.init_video = open_init_video,
		.init_audio = open_init_audio,
		.log_no_streams = open_log_no_streams,
		.measure_duration = open_measure_duration,
	};

	return mp_open_seek_open(&host);
}

/* The media's steps that the loop of the thread calls (media-thread.h). */

static struct mp_media_facts host_facts(void *opaque)
{
	mp_media_t *m = opaque;
	return (struct mp_media_facts){
		.has_video = os_atomic_load_bool(&m->has_video),
		.has_audio = os_atomic_load_bool(&m->has_audio),
		.is_local_file = m->is_local_file,
		.has_preload_cb = m->v_preload_cb != NULL,
		.has_stop_cb = m->stop_cb != NULL,
		.start_time = m->start_time,
	};
}

static struct mp_media_state host_state(void *opaque)
{
	mp_media_t *m = opaque;
	pthread_mutex_lock(&m->mutex);
	struct mp_media_state state = {.active = m->ctl.active, .pause = m->ctl.pause};
	pthread_mutex_unlock(&m->mutex);
	return state;
}

static bool host_wait(void *opaque)
{
	mp_media_t *m = opaque;
	return os_sem_wait(m->sem) >= 0;
}

static bool host_sleep(void *opaque)
{
	return mp_media_sleep(opaque);
}

static struct mp_control_turn host_take(void *opaque)
{
	mp_media_t *m = opaque;
	pthread_mutex_lock(&m->mutex);
	struct mp_control_turn turn = mp_control_take(&m->ctl);
	pthread_mutex_unlock(&m->mutex);
	return turn;
}

static void host_reset_ts(void *opaque)
{
	reset_ts(opaque);
}

static void host_seek_to(void *opaque, int64_t pos, bool exact)
{
	seek_to(opaque, pos, exact);
}

static void host_seek_next_ts(void *opaque)
{
	mp_media_t *m = opaque;
	m->seek_next_ts = true;
}

static void host_due_now(void *opaque)
{
	mp_media_t *m = opaque;
	m->next_ns = 0;
}

static bool host_preload_ready(void *opaque)
{
	mp_media_t *m = opaque;
	return m->obsframe.data[0] != NULL;
}

static void host_send_preload_frame(void *opaque)
{
	mp_media_t *m = opaque;
	m->v_preload_cb(m->opaque, &m->obsframe);
}

static void host_next_video(void *opaque, bool preload)
{
	mp_media_next_video(opaque, preload);
}

static void host_next_audio(void *opaque)
{
	mp_media_next_audio(opaque);
}

static bool host_prepare(void *opaque)
{
	return mp_media_prepare_frames(opaque);
}

static bool host_ended(void *opaque)
{
	mp_media_t *m = opaque;
	return mp_clock_ended(m->has_video, m->v.frame_ready, m->has_audio, m->a.frame_ready);
}

static bool host_held(void *opaque)
{
	mp_media_t *m = opaque;
	return m->last_frame_held;
}

static void host_set_held(void *opaque, bool held)
{
	mp_media_t *m = opaque;
	m->last_frame_held = held;
}

static bool host_looping(void *opaque)
{
	mp_media_t *m = opaque;
	pthread_mutex_lock(&m->mutex);
	bool looping = m->ctl.looping;
	pthread_mutex_unlock(&m->mutex);
	return looping;
}

static bool host_hold(void *opaque)
{
	return mp_media_hold(opaque);
}

static void host_end(void *opaque)
{
	mp_media_t *m = opaque;
	pthread_mutex_lock(&m->mutex);
	mp_control_end(&m->ctl);
	pthread_mutex_unlock(&m->mutex);
}

static int64_t host_begin_reset(void *opaque)
{
	return mp_media_begin_reset(opaque);
}

static struct mp_control_reset host_take_reset(void *opaque)
{
	mp_media_t *m = opaque;
	pthread_mutex_lock(&m->mutex);
	struct mp_control_reset pending = mp_control_begin_reset(&m->ctl);
	pthread_mutex_unlock(&m->mutex);
	return pending;
}

static void host_restart_clock(void *opaque, bool active, int64_t offset)
{
	mp_media_restart_clock(opaque, active, offset);
}

static void host_clear_pause(void *opaque)
{
	mp_media_t *m = opaque;
	m->ctl.pause = false;
}

static bool host_stop_superseded(void *opaque)
{
	mp_media_t *m = opaque;
	pthread_mutex_lock(&m->mutex);
	bool superseded = mp_control_stop_superseded(&m->ctl);
	pthread_mutex_unlock(&m->mutex);
	return superseded;
}

static void host_report_stop(void *opaque)
{
	mp_media_t *m = opaque;
	m->stop_cb(m->opaque);
}

static void host_advance(void *opaque)
{
	mp_media_calc_next_ns(opaque);
}

static struct mp_media_host mp_media_host(mp_media_t *m)
{
	return (struct mp_media_host){
		.opaque = m,
		.facts = host_facts,
		.state = host_state,
		.wait = host_wait,
		.sleep = host_sleep,
		.take = host_take,
		.reset_ts = host_reset_ts,
		.seek_to = host_seek_to,
		.seek_next_ts = host_seek_next_ts,
		.due_now = host_due_now,
		.preload_ready = host_preload_ready,
		.send_preload_frame = host_send_preload_frame,
		.next_video = host_next_video,
		.next_audio = host_next_audio,
		.prepare = host_prepare,
		.ended = host_ended,
		.held = host_held,
		.set_held = host_set_held,
		.looping = host_looping,
		.hold = host_hold,
		.end = host_end,
		.begin_reset = host_begin_reset,
		.take_reset = host_take_reset,
		.restart_clock = host_restart_clock,
		.clear_pause = host_clear_pause,
		.stop_superseded = host_stop_superseded,
		.report_stop = host_report_stop,
		.advance = host_advance,
	};
}

/* The preload cache's decode (cache.c) resets and ends the media through
 * these. */
bool mp_media_reset(mp_media_t *m);
bool mp_media_reset(mp_media_t *m)
{
	const struct mp_media_host host = mp_media_host(m);
	return mp_media_thread_reset(&host);
}

bool mp_media_eof(mp_media_t *m);
bool mp_media_eof(mp_media_t *m)
{
	const struct mp_media_host host = mp_media_host(m);
	return mp_media_thread_eof(&host);
}

static inline bool mp_media_thread(mp_media_t *m)
{
	os_set_thread_name("mp_media_thread");

	if (!mp_media_init2(m)) {
		return false;
	}

	const struct mp_media_host host = mp_media_host(m);
	return mp_media_thread_run(&host);
}

static void *mp_media_thread_start(void *opaque)
{
	mp_media_t *m = opaque;

	if (!mp_media_thread(m)) {
		if (m->stop_cb) {
			m->stop_cb(m->opaque);
		}
	}

	return NULL;
}

/* The steps of the public lifecycle (media-life.h): opaque is a struct
 * mp_life_ctx, info set only while mp_media_init() runs. */
struct mp_life_ctx {
	mp_media_t *m;
	const struct mp_media_info *info;
};

static struct mp_life_options life_options(void *opaque)
{
	const struct mp_media_info *info = ((struct mp_life_ctx *)opaque)->info;
	struct mp_life_options options = {
		.is_local_file = info->is_local_file,
		.full_decode = info->full_decode,
		.measure_duration = info->measure_duration,
		.speed = info->speed,
	};
	return options;
}

static void life_prepare(void *opaque, struct mp_life_settings settings)
{
	struct mp_life_ctx *c = opaque;
	mp_media_t *media = c->m;
	const struct mp_media_info *info = c->info;

	memset(media, 0, sizeof(*media));
	pthread_mutex_init_value(&media->mutex);
	media->opaque = info->opaque;
	media->v_cb = info->v_cb;
	media->a_cb = info->a_cb;
	media->stop_cb = info->stop_cb;
	media->ffmpeg_options = info->ffmpeg_options ? bstrdup(info->ffmpeg_options) : NULL;
	media->v_seek_cb = info->v_seek_cb;
	media->v_preload_cb = info->v_preload_cb;
	media->force_range = info->force_range;
	media->is_linear_alpha = info->is_linear_alpha;
	media->buffering = info->buffering;
	media->speed = settings.speed;
	media->request_preload = info->request_preload;
	media->is_local_file = info->is_local_file;
	media->measure_duration = settings.measure_duration;
	da_init(media->packet_pool);
}

static void life_register_ffmpeg(void *opaque)
{
	UNUSED_PARAMETER(opaque);

	static bool initialized = false;
	if (!initialized) {
		avdevice_register_all();
		avformat_network_init();
		initialized = true;
	}
}

static void life_start_clock(void *opaque)
{
	UNUSED_PARAMETER(opaque);

	if (!base_sys_ts)
		base_sys_ts = (int64_t)os_gettime_ns();
}

static bool life_init_mutex(void *opaque)
{
	return pthread_mutex_init(&((struct mp_life_ctx *)opaque)->m->mutex, NULL) == 0;
}

static bool life_init_sem(void *opaque)
{
	return os_sem_init(&((struct mp_life_ctx *)opaque)->m->sem, 0) == 0;
}

static bool life_init_wake(void *opaque)
{
	return os_event_init(&((struct mp_life_ctx *)opaque)->m->wake, OS_EVENT_TYPE_AUTO) == 0;
}

static void life_log_failed(void *opaque, int failure)
{
	UNUSED_PARAMETER(opaque);

	switch (failure) {
	case MP_LIFE_NO_MUTEX:
		blog(LOG_WARNING, "MP: Failed to init mutex");
		break;
	case MP_LIFE_NO_SEMAPHORE:
		blog(LOG_WARNING, "MP: Failed to init semaphore");
		break;
	case MP_LIFE_NO_WAKE:
		blog(LOG_WARNING, "MP: Failed to init wake event");
		break;
	default:
		blog(LOG_WARNING, "MP: Could not create media thread");
		break;
	}
}

static void life_copy_source(void *opaque)
{
	struct mp_life_ctx *c = opaque;
	mp_media_t *m = c->m;
	const struct mp_media_info *info = c->info;

	m->path = info->path ? bstrdup(info->path) : NULL;
	m->format_name = info->format ? bstrdup(info->format) : NULL;
	m->hw = info->hardware_decoding;
}

static bool life_create_thread(void *opaque)
{
	mp_media_t *m = ((struct mp_life_ctx *)opaque)->m;
	return pthread_create(&m->thread, NULL, mp_media_thread_start, m) == 0;
}

static void life_set_thread_valid(void *opaque)
{
	((struct mp_life_ctx *)opaque)->m->thread_valid = true;
}

static void life_lock(void *opaque)
{
	pthread_mutex_lock(&((struct mp_life_ctx *)opaque)->m->mutex);
}

static void life_unlock(void *opaque)
{
	pthread_mutex_unlock(&((struct mp_life_ctx *)opaque)->m->mutex);
}

static void life_wake(void *opaque)
{
	mp_media_wake(((struct mp_life_ctx *)opaque)->m);
}

static void life_control(void *opaque, struct mp_life_command command)
{
	struct mp_media_control *ctl = &((struct mp_life_ctx *)opaque)->m->ctl;

	switch (command.kind) {
	case MP_LIFE_PLAY:
		mp_control_play(ctl, command.looping, command.reconnecting);
		break;
	case MP_LIFE_PLAY_PAUSE:
		mp_control_play_pause(ctl, command.pause);
		break;
	case MP_LIFE_PRELOAD:
		mp_control_preload_frame(ctl);
		break;
	case MP_LIFE_STOP:
		mp_control_stop(ctl);
		break;
	case MP_LIFE_SEEK:
		mp_control_seek(ctl, command.pos);
		break;
	default:
		mp_control_kill(ctl);
		break;
	}
}

static struct mp_life_preload life_preload(void *opaque)
{
	const mp_media_t *m = ((struct mp_life_ctx *)opaque)->m;
	struct mp_life_preload p = {
		.request_preload = m->request_preload,
		.thread_valid = m->thread_valid,
		.has_preload_cb = m->v_preload_cb != NULL,
	};
	return p;
}

static bool life_thread_valid(void *opaque)
{
	return ((struct mp_life_ctx *)opaque)->m->thread_valid;
}

static void life_join(void *opaque)
{
	pthread_join(((struct mp_life_ctx *)opaque)->m->thread, NULL);
}

static void life_free_decoders(void *opaque)
{
	mp_media_t *m = ((struct mp_life_ctx *)opaque)->m;
	mp_decode_free(&m->v);
	mp_decode_free(&m->a);
}

static void life_free_packets(void *opaque)
{
	mp_media_t *m = ((struct mp_life_ctx *)opaque)->m;
	for (size_t i = 0; i < m->packet_pool.num; i++)
		av_packet_free(&m->packet_pool.array[i]);
	da_free(m->packet_pool);
}

static void life_close_input(void *opaque)
{
	avformat_close_input(&((struct mp_life_ctx *)opaque)->m->fmt);
}

static void life_destroy_mutex(void *opaque)
{
	pthread_mutex_destroy(&((struct mp_life_ctx *)opaque)->m->mutex);
}

static void life_destroy_sem(void *opaque)
{
	os_sem_destroy(((struct mp_life_ctx *)opaque)->m->sem);
}

static bool life_has_wake(void *opaque)
{
	return ((struct mp_life_ctx *)opaque)->m->wake != NULL;
}

static void life_destroy_wake(void *opaque)
{
	os_event_destroy(((struct mp_life_ctx *)opaque)->m->wake);
}

static void life_free_scaler(void *opaque)
{
	mp_media_t *m = ((struct mp_life_ctx *)opaque)->m;
	sws_freeContext(m->swscale);
	av_freep(&m->scale_pic[0]);
}

static void life_free_strings(void *opaque)
{
	mp_media_t *m = ((struct mp_life_ctx *)opaque)->m;
	bfree(m->path);
	bfree(m->format_name);
	bfree(m->ffmpeg_options);
}

static void life_clear(void *opaque)
{
	mp_media_t *media = ((struct mp_life_ctx *)opaque)->m;
	memset(media, 0, sizeof(*media));
	pthread_mutex_init_value(&media->mutex);
}

static struct mp_life_position life_position(void *opaque)
{
	mp_media_t *m = ((struct mp_life_ctx *)opaque)->m;
	struct mp_life_position p = {
		.base_pts = mp_media_get_base_pts(m),
		.speed = m->speed,
		.start_time = m->start_time,
	};
	return p;
}

/* The header values, published with m->fmt under the mutex (#6496); the
 * context itself is not read, the media thread changes it while reading
 * packets (#6702). */
static struct mp_life_facts life_facts(void *opaque)
{
	const mp_media_t *m = ((struct mp_life_ctx *)opaque)->m;
	struct mp_life_facts f = {
		.has_fmt = m->fmt != NULL,
		.video_index = m->header_video_stream,
		.nb_frames = m->header_nb_frames,
		.rate_num = m->header_frame_rate.num,
		.rate_den = m->header_frame_rate.den,
		.header_duration = m->header_duration,
		.measured_duration = m->measured_duration,
		.measured_frames = m->measured_frames,
	};
	return f;
}

static void life_log_no_video(void *opaque)
{
	UNUSED_PARAMETER(opaque);
	blog(LOG_WARNING, "MP: Getting number of frames failed: No "
			  "video stream in media file!");
}

static void life_log_estimate(void *opaque)
{
	UNUSED_PARAMETER(opaque);
	blog(LOG_DEBUG, "MP: nb_frames not set, estimating using frame "
			"rate and duration");
}

static struct mp_life_host mp_life_host(struct mp_life_ctx *c)
{
	struct mp_life_host h = {
		.opaque = c,
		.options = life_options,
		.prepare = life_prepare,
		.register_ffmpeg = life_register_ffmpeg,
		.start_clock = life_start_clock,
		.init_mutex = life_init_mutex,
		.init_sem = life_init_sem,
		.init_wake = life_init_wake,
		.log_failed = life_log_failed,
		.copy_source = life_copy_source,
		.create_thread = life_create_thread,
		.set_thread_valid = life_set_thread_valid,
		.lock = life_lock,
		.unlock = life_unlock,
		.wake = life_wake,
		.control = life_control,
		.preload = life_preload,
		.thread_valid = life_thread_valid,
		.join = life_join,
		.free_decoders = life_free_decoders,
		.free_packets = life_free_packets,
		.close_input = life_close_input,
		.destroy_mutex = life_destroy_mutex,
		.destroy_sem = life_destroy_sem,
		.has_wake = life_has_wake,
		.destroy_wake = life_destroy_wake,
		.free_scaler = life_free_scaler,
		.free_strings = life_free_strings,
		.clear = life_clear,
		.position = life_position,
		.facts = life_facts,
		.log_no_video = life_log_no_video,
		.log_estimate = life_log_estimate,
	};
	return h;
}

bool mp_media_init(mp_media_t *media, const struct mp_media_info *info)
{
	struct mp_life_ctx c = {media, info};
	const struct mp_life_host host = mp_life_host(&c);
	return mp_life_init(&host);
}

void mp_media_free(mp_media_t *media)
{
	if (!media)
		return;

	struct mp_life_ctx c = {media, NULL};
	const struct mp_life_host host = mp_life_host(&c);
	mp_life_free(&host);
}

static void mp_media_command(mp_media_t *m, struct mp_life_command command)
{
	struct mp_life_ctx c = {m, NULL};
	const struct mp_life_host host = mp_life_host(&c);
	mp_life_command(&host, command);
}

void mp_media_play(mp_media_t *m, bool loop, bool reconnecting)
{
	struct mp_life_command command = {.kind = MP_LIFE_PLAY, .looping = loop, .reconnecting = reconnecting};
	mp_media_command(m, command);
}

void mp_media_play_pause(mp_media_t *m, bool pause)
{
	struct mp_life_command command = {.kind = MP_LIFE_PLAY_PAUSE, .pause = pause};
	mp_media_command(m, command);
}

void mp_media_preload_frame(mp_media_t *m)
{
	struct mp_life_ctx c = {m, NULL};
	const struct mp_life_host host = mp_life_host(&c);
	mp_life_preload_frame(&host);
}

void mp_media_stop(mp_media_t *m)
{
	struct mp_life_command command = {.kind = MP_LIFE_STOP};
	mp_media_command(m, command);
}

int64_t mp_media_get_current_time(mp_media_t *m)
{
	struct mp_life_ctx c = {m, NULL};
	const struct mp_life_host host = mp_life_host(&c);
	return mp_life_current_time(&host);
}

int64_t mp_media_get_frames(mp_media_t *m)
{
	struct mp_life_ctx c = {m, NULL};
	const struct mp_life_host host = mp_life_host(&c);
	return mp_life_frames(&host);
}

int64_t mp_media_get_duration(mp_media_t *m)
{
	struct mp_life_ctx c = {m, NULL};
	const struct mp_life_host host = mp_life_host(&c);
	return mp_life_duration(&host);
}

void mp_media_seek(mp_media_t *m, int64_t pos)
{
	struct mp_life_command command = {.kind = MP_LIFE_SEEK, .pos = pos};
	mp_media_command(m, command);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef FIXED_1_0
#undef MP_LIVE_PROBESIZE
#undef MP_LIVE_ANALYZE_DURATION_US
