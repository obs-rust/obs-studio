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

static inline enum video_format convert_pixel_format(int f)
{
	switch (f) {
	case AV_PIX_FMT_NONE:
		return VIDEO_FORMAT_NONE;
	case AV_PIX_FMT_YUV420P:
		return VIDEO_FORMAT_I420;
	case AV_PIX_FMT_YUYV422:
		return VIDEO_FORMAT_YUY2;
	case AV_PIX_FMT_YUV422P:
		return VIDEO_FORMAT_I422;
	case AV_PIX_FMT_YUV422P10LE:
		return VIDEO_FORMAT_I210;
	case AV_PIX_FMT_YUV444P:
		return VIDEO_FORMAT_I444;
	case AV_PIX_FMT_YUV444P12LE:
		return VIDEO_FORMAT_I412;
	case AV_PIX_FMT_UYVY422:
		return VIDEO_FORMAT_UYVY;
	case AV_PIX_FMT_YVYU422:
		return VIDEO_FORMAT_YVYU;
	case AV_PIX_FMT_NV12:
		return VIDEO_FORMAT_NV12;
	case AV_PIX_FMT_RGBA:
		return VIDEO_FORMAT_RGBA;
	case AV_PIX_FMT_BGRA:
		return VIDEO_FORMAT_BGRA;
	case AV_PIX_FMT_YUVA420P:
		return VIDEO_FORMAT_I40A;
	case AV_PIX_FMT_YUV420P10LE:
		return VIDEO_FORMAT_I010;
	case AV_PIX_FMT_YUVA422P:
		return VIDEO_FORMAT_I42A;
	case AV_PIX_FMT_YUVA444P:
		return VIDEO_FORMAT_YUVA;
	case AV_PIX_FMT_YUVA444P12LE:
		return VIDEO_FORMAT_YA2L;
	case AV_PIX_FMT_BGR0:
		return VIDEO_FORMAT_BGRX;
	case AV_PIX_FMT_P010LE:
		return VIDEO_FORMAT_P010;
	default:;
	}

	return VIDEO_FORMAT_NONE;
}

static inline enum audio_format convert_sample_format(int f)
{
	switch (f) {
	case AV_SAMPLE_FMT_U8:
		return AUDIO_FORMAT_U8BIT;
	case AV_SAMPLE_FMT_S16:
		return AUDIO_FORMAT_16BIT;
	case AV_SAMPLE_FMT_S32:
		return AUDIO_FORMAT_32BIT;
	case AV_SAMPLE_FMT_FLT:
		return AUDIO_FORMAT_FLOAT;
	case AV_SAMPLE_FMT_U8P:
		return AUDIO_FORMAT_U8BIT_PLANAR;
	case AV_SAMPLE_FMT_S16P:
		return AUDIO_FORMAT_16BIT_PLANAR;
	case AV_SAMPLE_FMT_S32P:
		return AUDIO_FORMAT_32BIT_PLANAR;
	case AV_SAMPLE_FMT_FLTP:
		return AUDIO_FORMAT_FLOAT_PLANAR;
	default:;
	}

	return AUDIO_FORMAT_UNKNOWN;
}

static inline enum speaker_layout convert_speaker_layout(uint8_t channels)
{
	switch (channels) {
	case 0:
		return SPEAKERS_UNKNOWN;
	case 1:
		return SPEAKERS_MONO;
	case 2:
		return SPEAKERS_STEREO;
	case 3:
		return SPEAKERS_2POINT1;
	case 4:
		return SPEAKERS_4POINT0;
	case 5:
		return SPEAKERS_4POINT1;
	case 6:
		return SPEAKERS_5POINT1;
	case 8:
		return SPEAKERS_7POINT1;
	default:
		return SPEAKERS_UNKNOWN;
	}
}

static inline enum video_colorspace convert_color_space(enum AVColorSpace s, enum AVColorTransferCharacteristic trc,
							enum AVColorPrimaries color_primaries)
{
	switch (s) {
	case AVCOL_SPC_BT709:
		return (trc == AVCOL_TRC_IEC61966_2_1) ? VIDEO_CS_SRGB : VIDEO_CS_709;
	case AVCOL_SPC_FCC:
	case AVCOL_SPC_BT470BG:
	case AVCOL_SPC_SMPTE170M:
	case AVCOL_SPC_SMPTE240M:
		return VIDEO_CS_601;
	case AVCOL_SPC_BT2020_NCL:
		return (trc == AVCOL_TRC_ARIB_STD_B67) ? VIDEO_CS_2100_HLG : VIDEO_CS_2100_PQ;
	default:
		return (color_primaries == AVCOL_PRI_BT2020)
			       ? ((trc == AVCOL_TRC_ARIB_STD_B67) ? VIDEO_CS_2100_HLG : VIDEO_CS_2100_PQ)
			       : VIDEO_CS_DEFAULT;
	}
}

static inline enum video_range_type convert_color_range(enum AVColorRange r)
{
	return r == AVCOL_RANGE_JPEG ? VIDEO_RANGE_FULL : VIDEO_RANGE_DEFAULT;
}

static inline struct mp_decode *get_packet_decoder(mp_media_t *media, const AVPacket *pkt)
{
	if (media->has_audio && pkt->stream_index == media->a.stream->index)
		return &media->a;
	if (media->has_video && pkt->stream_index == media->v.stream->index)
		return &media->v;

	return NULL;
}

void mp_media_free_packet(struct mp_media *media, AVPacket *pkt)
{
	av_packet_unref(pkt);
	da_push_back(media->packet_pool, &pkt);
}

static int mp_media_next_packet(mp_media_t *media)
{
	AVPacket *pkt;
	AVPacket **const cached = da_end(media->packet_pool);
	if (cached) {
		pkt = *cached;
		da_pop_back(media->packet_pool);
	} else {
		pkt = av_packet_alloc();
	}

	int ret = av_read_frame(media->fmt, pkt);
	if (ret < 0) {
		if (ret != AVERROR_EOF && ret != AVERROR_EXIT)
			blog(LOG_WARNING, "MP: av_read_frame failed: %s (%d)", av_err2str(ret), ret);
		/* Back to the pool: it was taken (or allocated) above, and a failed
		 * read (timeout, EOF, abort) leaves it unused. */
		mp_media_free_packet(media, pkt);
		return ret;
	}

	struct mp_decode *d = get_packet_decoder(media, pkt);
	if (d && pkt->size) {
		mp_decode_push_packet(d, pkt);
	} else {
		mp_media_free_packet(media, pkt);
	}

	return ret;
}

static inline bool mp_media_ready_to_start(mp_media_t *m)
{
	if (m->has_audio && !m->a.eof && !m->a.frame_ready)
		return false;
	if (m->has_video && !m->v.eof && !m->v.frame_ready)
		return false;
	return true;
}

static inline bool mp_decode_frame(struct mp_decode *d)
{
	return d->frame_ready || mp_decode_next(d);
}

static inline int get_sws_colorspace(enum AVColorSpace cs)
{
	switch (cs) {
	case AVCOL_SPC_BT709:
		return SWS_CS_ITU709;
	case AVCOL_SPC_FCC:
		return SWS_CS_FCC;
	case AVCOL_SPC_BT470BG:
		return SWS_CS_ITU624;
	case AVCOL_SPC_SMPTE170M:
		return SWS_CS_SMPTE170M;
	case AVCOL_SPC_SMPTE240M:
		return SWS_CS_SMPTE240M;
	case AVCOL_SPC_BT2020_NCL:
		return SWS_CS_BT2020;
	default:
		break;
	}

	return SWS_CS_ITU709;
}

static inline int get_sws_range(enum AVColorRange r)
{
	return r == AVCOL_RANGE_JPEG ? 1 : 0;
}

#define FIXED_1_0 (1 << 16)

static void mp_media_free_scaling(mp_media_t *m)
{
	sws_freeContext(m->swscale);
	m->swscale = NULL;
	av_freep(&m->scale_pic[0]);
	m->scale_ready = false;
}

static bool mp_media_init_scaling(mp_media_t *m, const AVFrame *f)
{
	int space = get_sws_colorspace(f->colorspace);
	int range = get_sws_range(f->color_range);
	const int *coeff = sws_getCoefficients(space);

	m->swscale = sws_getCachedContext(NULL, f->width, f->height, f->format, f->width, f->height, m->scale_format,
					  SWS_POINT, NULL, NULL, NULL);
	if (!m->swscale) {
		blog(LOG_WARNING, "MP: Failed to initialize scaler");
		return false;
	}

	sws_setColorspaceDetails(m->swscale, coeff, range, coeff, range, 0, FIXED_1_0, FIXED_1_0);

	int ret = av_image_alloc(m->scale_pic, m->scale_linesizes, f->width, f->height, m->scale_format, 32);
	if (ret < 0) {
		blog(LOG_WARNING, "MP: Failed to create scale pic data");
		mp_media_free_scaling(m);
		return false;
	}

	m->scale_src_format = f->format;
	m->scale_src_width = f->width;
	m->scale_src_height = f->height;
	m->scale_space = space;
	m->scale_range = range;
	m->scale_ready = false;
	return true;
}

/* A seek starts decoding at the keyframe before the seek position; the
 * frames before the position are decoded (later frames need them) but not
 * shown or played. */
static inline void mp_media_drop_before_seek_target(mp_media_t *m, struct mp_decode *d)
{
	if (d->frame_ready && d->next_pts <= m->seek_target_ns)
		d->frame_ready = false;
}

/* The size, pixel format and colour details of a stream can change from
 * one frame to the next (adaptive streams, files assembled from parts), so
 * check every frame against the scaler and rebuild it, or drop it once the
 * frames no longer need conversion. */
static bool mp_media_check_scaling(mp_media_t *m)
{
	const AVFrame *f = m->v.frame;

	m->scale_format = closest_format(f->format);
	if (m->scale_format == f->format) {
		if (m->swscale)
			mp_media_free_scaling(m);
		return true;
	}

	if (m->swscale && f->format == m->scale_src_format && f->width == m->scale_src_width &&
	    f->height == m->scale_src_height) {
		int space = get_sws_colorspace(f->colorspace);
		int range = get_sws_range(f->color_range);
		if (space != m->scale_space || range != m->scale_range) {
			const int *coeff = sws_getCoefficients(space);
			sws_setColorspaceDetails(m->swscale, coeff, range, coeff, range, 0, FIXED_1_0, FIXED_1_0);
			m->scale_space = space;
			m->scale_range = range;
			m->scale_ready = false;
		}
		return true;
	}

	mp_media_free_scaling(m);
	return mp_media_init_scaling(m, f);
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

bool mp_media_prepare_frames(mp_media_t *m);
bool mp_media_prepare_frames(mp_media_t *m)
{
	bool actively_seeking = m->seek_next_ts && m->pause;

	while (!mp_media_ready_to_start(m)) {
		if (!m->eof) {
			int ret = mp_media_next_packet(m);
			if (ret == AVERROR_EOF || ret == AVERROR_EXIT) {
				if (!actively_seeking) {
					m->eof = true;
				} else {
					break;
				}
			} else if (ret < 0) {
				return false;
			}
		}

		/* kind of a cheap fix, but because a stinger might be
		 * interrupted and restart playback, the request_preload signal
		 * might happen when the current frame is invalid, so clear out
		 * these pointers to signify they're not valid. (the obsframe
		 * structure is only used in the media thread, so this isn't a
		 * threading issue) */
		m->obsframe.data[0] = NULL;

		if (m->has_video) {
			if (!m->v.frame_ready)
				m->scale_ready = false;
			if (!mp_decode_frame(&m->v))
				return false;
		}
		if (m->has_audio && !mp_decode_frame(&m->a))
			return false;

		if (m->seek_exact) {
			if (m->has_video)
				mp_media_drop_before_seek_target(m, &m->v);
			if (m->has_audio)
				mp_media_drop_before_seek_target(m, &m->a);
		}
	}

	if (mp_media_ready_to_start(m))
		m->seek_exact = false;

	if (m->has_video && m->v.frame_ready) {
		if (!mp_media_check_scaling(m))
			return false;
		/* Run software pixel-format conversion before the inter-frame sleep
		 * so waking at the presentation deadline delivers the frame directly (#6564). */
		if (m->swscale && !m->scale_ready && (m->v_cb || m->v_preload_cb || m->v_seek_cb) &&
		    (m->is_local_file || m->v.got_first_keyframe || mp_decode_is_keyframe(&m->v, m->v.frame))) {
			(void)mp_media_scale_frame(m);
		}
	}

	return true;
}

static inline int64_t mp_media_get_next_min_pts(mp_media_t *m)
{
	int64_t min_next_ns = 0x7FFFFFFFFFFFFFFFLL;

	if (m->has_video && m->v.frame_ready) {
		if (m->v.frame_pts < min_next_ns)
			min_next_ns = m->v.frame_pts;
	}
	if (m->has_audio && m->a.frame_ready) {
		if (m->a.frame_pts < min_next_ns)
			min_next_ns = m->a.frame_pts;
	}

	return min_next_ns;
}

static inline int64_t mp_media_get_base_pts(mp_media_t *m)
{
	int64_t base_ts = 0;

	if (os_atomic_load_bool(&m->has_video) && m->v.next_pts > base_ts)
		base_ts = m->v.next_pts;
	if (os_atomic_load_bool(&m->has_audio) && m->a.next_pts > base_ts)
		base_ts = m->a.next_pts;

	return base_ts;
}

/* maximum timestamp variance in nanoseconds */
#define MAX_TS_VAR 2000000000LL

/* longest the last frame is held when playback ends, in nanoseconds (the
 * same limit as the wait between two frames) */
#define MAX_HOLD_NS 3000000000LL

static inline bool mp_media_can_play_frame(mp_media_t *m, struct mp_decode *d)
{
	if (m->full_decode)
		return d->frame_ready;
	return d->frame_ready && (d->frame_pts <= m->next_pts_ns || (d->frame_pts - m->next_pts_ns > MAX_TS_VAR));
}

void mp_media_next_audio(mp_media_t *m);
void mp_media_next_audio(mp_media_t *m)
{
	struct mp_decode *d = &m->a;
	struct obs_source_audio audio = {0};
	AVFrame *f = d->frame;

	if (!mp_media_can_play_frame(m, d))
		return;

	d->frame_ready = false;
	if (!m->a_cb)
		return;

	for (size_t i = 0; i < MAX_AV_PLANES; i++)
		audio.data[i] = f->data[i];

	audio.samples_per_sec = (uint32_t)(f->sample_rate * m->speed / 100);
	audio.speakers = convert_speaker_layout((uint8_t)f->ch_layout.nb_channels);
	audio.format = convert_sample_format(f->format);
	audio.frames = (uint32_t)f->nb_samples;
	audio.timestamp = m->full_decode
				  ? (uint64_t)d->frame_pts
				  : (uint64_t)(m->base_ts + d->frame_pts - m->start_ts + m->play_sys_ts - base_sys_ts);

	if (audio.format == AUDIO_FORMAT_UNKNOWN)
		return;

	m->a_cb(m->opaque, &audio);
}

void mp_media_next_video(mp_media_t *m, bool preload);
void mp_media_next_video(mp_media_t *m, bool preload)
{
	struct mp_decode *d = &m->v;
	struct obs_source_frame *frame = &m->obsframe;
	enum video_format new_format;
	enum video_colorspace new_space;
	enum video_range_type new_range;
	AVFrame *f = d->frame;

	if (!preload) {
		if (!mp_media_can_play_frame(m, d))
			return;

		d->frame_ready = false;
		m->v_output_interval = d->frame_pts - m->v_output_pts;
		m->v_output_pts = d->frame_pts;

		if (!m->v_cb) {
			m->scale_ready = false;
			return;
		}
	} else if (!d->frame_ready) {
		return;
	}

	if (!f->width || !f->height) {
		if (!preload)
			m->scale_ready = false;
		blog(LOG_ERROR, "MP: media frame width or height are zero ('%s': %" PRIu32 "x%" PRIu32 ")", m->path,
		     f->width, f->height);
		return;
	}

	bool flip = false;
	if (m->swscale) {
		if (!mp_media_scale_frame(m)) {
			if (!preload)
				m->scale_ready = false;
			return;
		}
		if (!preload)
			m->scale_ready = false;

		flip = m->scale_linesizes[0] < 0 && m->scale_linesizes[1] == 0;
		for (size_t i = 0; i < 4; i++) {
			frame->data[i] = m->scale_pic[i];
			frame->linesize[i] = (uint32_t)abs(m->scale_linesizes[i]);
		}

	} else {
		if (!preload)
			m->scale_ready = false;
		flip = f->linesize[0] < 0 && f->linesize[1] == 0;

		for (size_t i = 0; i < MAX_AV_PLANES; i++) {
			frame->data[i] = f->data[i];
			frame->linesize[i] = (uint32_t)abs(f->linesize[i]);
		}
	}

	if (flip)
		frame->data[0] -= frame->linesize[0] * ((size_t)f->height - 1);

	new_format = convert_pixel_format(m->scale_format);
	new_space = convert_color_space(f->colorspace, f->color_trc, f->color_primaries);
	new_range = m->force_range == VIDEO_RANGE_DEFAULT ? convert_color_range(f->color_range) : m->force_range;

	if (new_format != frame->format || new_space != m->cur_space || new_range != m->cur_range) {
		bool success;

		frame->format = new_format;
		frame->full_range = new_range == VIDEO_RANGE_FULL;

		success = video_format_get_parameters_for_format(new_space, new_range, new_format, frame->color_matrix,
								 frame->color_range_min, frame->color_range_max);

		frame->format = new_format;
		m->cur_space = new_space;
		m->cur_range = new_range;

		if (!success) {
			frame->format = VIDEO_FORMAT_NONE;
			return;
		}
	}

	if (frame->format == VIDEO_FORMAT_NONE)
		return;

	frame->timestamp = m->full_decode
				   ? (uint64_t)d->frame_pts
				   : (uint64_t)(m->base_ts + d->frame_pts - m->start_ts + m->play_sys_ts - base_sys_ts);

	frame->width = (uint32_t)f->width;
	frame->height = (uint32_t)f->height;
	frame->max_luminance = d->max_luminance;
	frame->flip = flip;
	frame->flags = m->is_linear_alpha ? OBS_SOURCE_FRAME_LINEAR_ALPHA : 0;
	switch (f->color_trc) {
	case AVCOL_TRC_BT709:
	case AVCOL_TRC_GAMMA22:
	case AVCOL_TRC_GAMMA28:
	case AVCOL_TRC_SMPTE170M:
	case AVCOL_TRC_SMPTE240M:
	case AVCOL_TRC_IEC61966_2_1:
		frame->trc = VIDEO_TRC_SRGB;
		break;
	case AVCOL_TRC_SMPTE2084:
		frame->trc = VIDEO_TRC_PQ;
		break;
	case AVCOL_TRC_ARIB_STD_B67:
		frame->trc = VIDEO_TRC_HLG;
		break;
	default:
		frame->trc = VIDEO_TRC_DEFAULT;
	}

	if (!m->is_local_file && !d->got_first_keyframe) {
		if (!mp_decode_is_keyframe(d, f))
			return;

		d->got_first_keyframe = true;
	}

	if (preload) {
		if (m->seek_next_ts && m->v_seek_cb) {
			m->v_seek_cb(m->opaque, frame);
		} else if (!m->request_preload) {
			m->v_preload_cb(m->opaque, frame);
		}
	} else {
		m->v_cb(m->opaque, frame);
	}
}

static void mp_media_calc_next_ns(mp_media_t *m)
{
	int64_t min_next_ns = mp_media_get_next_min_pts(m);
	int64_t delta = min_next_ns - m->next_pts_ns;

	if (m->seek_next_ts) {
		delta = 0;
		m->seek_next_ts = false;
	} else {
#ifdef _DEBUG
		assert(delta >= 0);
#endif
		if (delta < 0)
			delta = 0;
		if (delta > 3000000000)
			delta = 0;
	}

	m->next_ns += (uint64_t)delta;
	m->next_pts_ns = min_next_ns;
}

/* pos is in microseconds. exact: play from pos itself, not from the keyframe
 * before it (a seek the user asked for, not a restart). */
static void seek_to(mp_media_t *m, int64_t pos, bool exact)
{
	AVStream *stream = m->fmt->streams[0];
	int64_t seek_pos = pos;
	int seek_flags;

	if (m->fmt->duration == AV_NOPTS_VALUE)
		seek_flags = AVSEEK_FLAG_FRAME;
	else
		seek_flags = AVSEEK_FLAG_BACKWARD;

	int64_t seek_target = seek_flags == AVSEEK_FLAG_BACKWARD
				      ? av_rescale_q(seek_pos, AV_TIME_BASE_Q, stream->time_base)
				      : seek_pos;

	if (m->is_local_file) {
		int ret = av_seek_frame(m->fmt, 0, seek_target, seek_flags);
		if (ret < 0) {
			blog(LOG_WARNING, "MP: Failed to seek: %s", av_err2str(ret));
		}

		/* The demuxer reads from the new position, so the end of the
		 * file reached before the seek no longer applies. It is
		 * reached early when a stream has no more packets: an album
		 * cover (an attached picture) is a video stream with a single
		 * frame, so reading ahead for the next video frame reads to
		 * the end of the file at once. Without this, playback ended
		 * right after a seek and started over. */
		m->eof = false;

		/* A backward seek lands on the keyframe at or before pos:
		 * decode from there and drop the frames before pos. Decoded
		 * pts are in nanoseconds and scaled by the speed. */
		m->seek_exact = exact && seek_flags == AVSEEK_FLAG_BACKWARD && ret >= 0;
		m->seek_target_ns = av_rescale_q(pos * 1000, (AVRational){1, m->speed}, (AVRational){1, 100});
	}

	if (m->has_video && m->is_local_file) {
		mp_decode_flush(&m->v);
		m->scale_ready = false;
		if (m->seek_next_ts && m->pause && m->v_preload_cb && mp_media_prepare_frames(m))
			mp_media_next_video(m, true);
	}
	if (m->has_audio && m->is_local_file)
		mp_decode_flush(&m->a);
}

bool mp_media_reset(mp_media_t *m);
bool mp_media_reset(mp_media_t *m)
{
	bool stopping;
	bool active;

	int64_t next_ts = mp_media_get_base_pts(m);
	int64_t offset = next_ts - m->next_pts_ns;
	/* The time stamps sent so far are counted from start_ts, so they end
	 * at base_ts + next_ts - start_ts: go on from there. Adding next_ts
	 * alone started every loop late by the start time of the file (the
	 * decoder delay of an .mp3, or more). start_ts is INT64_MAX when no
	 * frame was ready. */
	int64_t played_from = m->start_ts <= next_ts ? m->start_ts : 0;

	m->eof = false;
	m->base_ts += next_ts - played_from;
	m->seek_next_ts = false;

	seek_to(m, m->start_time, false);

	pthread_mutex_lock(&m->mutex);
	stopping = m->stopping;
	active = m->active;
	m->stopping = false;
	pthread_mutex_unlock(&m->mutex);

	if (!mp_media_prepare_frames(m))
		return false;

	if (active) {
		if (!m->play_sys_ts)
			m->play_sys_ts = (int64_t)os_gettime_ns();
		m->start_ts = m->next_pts_ns = mp_media_get_next_min_pts(m);
		if (m->next_ns)
			m->next_ns += (uint64_t)offset;
	} else {
		m->start_ts = m->next_pts_ns = mp_media_get_next_min_pts(m);
		m->play_sys_ts = (int64_t)os_gettime_ns();
		m->next_ns = 0;
	}

	m->pause = false;

	if (!active && m->is_local_file && m->v_preload_cb)
		mp_media_next_video(m, true);

	/* A Play after the stop flag was read above (Stop and Play on the
	 * same tick) starts playback again: the stop is superseded and must
	 * not be reported, or the source reports a playing media as ended
	 * (#7000). mp_media_play() sets active under the mutex. */
	if (stopping) {
		pthread_mutex_lock(&m->mutex);
		stopping = !m->active;
		pthread_mutex_unlock(&m->mutex);
	}
	if (stopping && m->stop_cb)
		m->stop_cb(m->opaque);
	return true;
}

/* A request (play, stop, seek, ...) wakes the thread at once, also out of
 * the sleep until the next frame, so it does not wait up to 200 ms (#6564). */
static inline void mp_media_wake(mp_media_t *m)
{
	os_sem_post(m->sem);
	if (m->wake)
		os_event_signal(m->wake);
}

/* Further behind its clock than this, the thread of a local file does not
 * catch up (obs-rust/obs-studio#7602). In nanoseconds. */
#define MAX_LAG_NS 250000000LL

/* The thread fell behind its clock: a frame callback or the decoder was
 * slow, or the machine was busy. Catching up would send every frame it
 * missed at once, with timestamps long past. libobs's clock for the source's
 * video stops while no frame comes, so it showed them late, but it placed
 * their audio by its timestamps: picture and sound came apart by about the
 * stall. Instead, playback goes on from where it is with a timestamp jump of
 * more than MAX_TS_VAR, on which libobs re-anchors the source's video and
 * its audio, both at the time the jump arrives, as it does after a restart
 * or a seek. */
static inline void mp_media_resume_after_lag(mp_media_t *m, uint64_t t)
{
	const int64_t lag = (int64_t)(t - m->next_ns);
	m->play_sys_ts += lag + MAX_TS_VAR + MAX_LAG_NS;
	m->next_ns = t;
}

static inline bool mp_media_sleep(mp_media_t *m)
{
	bool timeout = false;

	if (!m->next_ns) {
		m->next_ns = os_gettime_ns();
	} else {
		const uint64_t t = os_gettime_ns();
		if (m->is_local_file && t > m->next_ns + (uint64_t)MAX_LAG_NS) {
			mp_media_resume_after_lag(m, t);
		} else if (m->next_ns > t) {
			const uint32_t delta_ms = (uint32_t)((m->next_ns - t + 500000) / 1000000);
			if (delta_ms > 0) {
				static const uint32_t timeout_ms = 200;
				timeout = delta_ms > timeout_ms;
				if (os_event_timedwait(m->wake, timeout ? timeout_ms : delta_ms) == 0)
					timeout = true;
			}
		}
	}

	return timeout;
}

bool mp_media_eof(mp_media_t *m);
bool mp_media_eof(mp_media_t *m)
{
	bool v_ended = !m->has_video || !m->v.frame_ready;
	bool a_ended = !m->has_audio || !m->a.frame_ready;
	bool eof = v_ended && a_ended;

	if (eof) {
		bool looping;

		pthread_mutex_lock(&m->mutex);
		looping = m->looping;
		if (!looping) {
			m->active = false;
			m->stopping = true;
		}
		pthread_mutex_unlock(&m->mutex);

		mp_media_reset(m);
	}

	return eof;
}

/* Playback that ends without looping keeps its last frame for that frame's
 * duration before it stops, as looping playback does before it starts over.
 * Stopping also clears the source (with "Show nothing when playback ends"),
 * which drops the frames libobs has not shown yet. libobs shows a buffered
 * async frame up to one frame interval plus one output frame after it is
 * output, so wait for that as well, and one more output frame for jitter. */
static bool mp_media_hold_last_frame(mp_media_t *m)
{
	bool v_ended = !m->has_video || !m->v.frame_ready;
	bool a_ended = !m->has_audio || !m->a.frame_ready;

	if (!v_ended || !a_ended) {
		m->last_frame_held = false;
		return false;
	}
	if (m->last_frame_held)
		return false;
	m->last_frame_held = true;

	pthread_mutex_lock(&m->mutex);
	bool looping = m->looping;
	pthread_mutex_unlock(&m->mutex);
	if (looping)
		return false;

	int64_t hold = mp_media_get_base_pts(m) - m->next_pts_ns;
	if (hold < 0 || hold > MAX_HOLD_NS)
		hold = 0;

	if (m->has_video) {
		int64_t interval = m->v_output_interval;
		if (interval < 0 || interval > MAX_HOLD_NS)
			interval = 0;
		hold += interval + 2 * (int64_t)obs_get_frame_interval_ns();
	}

	if (!hold)
		return false;

	m->next_ns += (uint64_t)hold;
	m->next_pts_ns += hold;
	return true;
}

static int interrupt_callback(void *data)
{
	mp_media_t *m = data;
	bool stop = false;
	uint64_t ts = os_gettime_ns();

	if ((ts - m->interrupt_poll_ts) > 20000000) {
		pthread_mutex_lock(&m->mutex);
		stop = m->kill || m->stopping;
		pthread_mutex_unlock(&m->mutex);

		m->interrupt_poll_ts = ts;
	}

	return stop;
}

#define RIST_PROTO "rist"
#define MP_LIVE_PROBESIZE (512 * 1024)
#define MP_LIVE_ANALYZE_DURATION_US 500000

static bool init_avformat(mp_media_t *m)
{
	const AVInputFormat *format = NULL;

	if (m->format_name && *m->format_name) {
		format = av_find_input_format(m->format_name);
		if (!format)
			blog(LOG_INFO,
			     "MP: Unable to find input format for "
			     "'%s'",
			     m->path);
	}

	AVDictionary *opts = NULL;
	bool is_rist = strncmp(m->path, RIST_PROTO, strlen(RIST_PROTO)) == 0;
	if (m->buffering && !m->is_local_file && !is_rist)
		av_dict_set_int(&opts, "buffer_size", m->buffering, 0);

	if (m->ffmpeg_options) {
		int ret = av_dict_parse_string(&opts, m->ffmpeg_options, "=", " ", 0);
		if (ret)
			blog(LOG_WARNING, "Failed to parse FFmpeg options: %s\n%s", av_err2str(ret), m->ffmpeg_options);
	}

	/* Open and probe a context of its own: avformat_open_input() frees it
	 * and stores NULL when it fails, and the stream info fills it in place,
	 * while mp_media_get_duration() and mp_media_get_frames() read m->fmt on
	 * the caller's thread. It goes to m->fmt, under the mutex, once the
	 * stream info is in (#6496). */
	AVFormatContext *fmt = avformat_alloc_context();
	if (m->buffering == 0) {
		fmt->flags |= AVFMT_FLAG_NOBUFFER;
	}
	if (!m->is_local_file) {
		if (m->buffering == 0) {
			/* Cap FFmpeg's default 5 MB / 5 s probe window on unbuffered live
			 * streams while keeping any explicit overrides from ffmpeg_options (#6564). */
			av_dict_set_int(&opts, "probesize", MP_LIVE_PROBESIZE, AV_DICT_DONT_OVERWRITE);
			av_dict_set_int(&opts, "analyzeduration", MP_LIVE_ANALYZE_DURATION_US, AV_DICT_DONT_OVERWRITE);
		}
		mp_media_set_network_timeouts(&opts, m->path);
		fmt->interrupt_callback.callback = interrupt_callback;
		fmt->interrupt_callback.opaque = m;
	}

	int ret = avformat_open_input(&fmt, m->path, format, opts ? &opts : NULL);
	av_dict_free(&opts);

	/* mp_media_play sets it under the mutex (#2101). */
	pthread_mutex_lock(&m->mutex);
	bool reconnecting = m->reconnecting;
	pthread_mutex_unlock(&m->mutex);

	if (ret < 0) {
		if (!reconnecting)
			blog(LOG_WARNING, "MP: Failed to open media: '%s'", m->path);
		return false;
	}

	if (avformat_find_stream_info(fmt, NULL) < 0) {
		blog(LOG_WARNING, "MP: Failed to find stream info for '%s'", m->path);
		avformat_close_input(&fmt);
		return false;
	}

	/* The readers on other threads get these, never the context: reading
	 * packets changes it without the mutex (#6702). */
	int v_stream = av_find_best_stream(fmt, AVMEDIA_TYPE_VIDEO, -1, -1, NULL, 0);

	pthread_mutex_lock(&m->mutex);
	m->fmt = fmt;
	m->start_time = fmt->start_time != AV_NOPTS_VALUE ? fmt->start_time : 0;
	m->header_duration = fmt->duration != AV_NOPTS_VALUE ? fmt->duration : 0;
	m->header_video_stream = v_stream;
	m->header_nb_frames = v_stream >= 0 ? fmt->streams[v_stream]->nb_frames : 0;
	m->header_frame_rate = v_stream >= 0 ? fmt->streams[v_stream]->avg_frame_rate : (AVRational){0, 1};
	m->reconnecting = false;
	pthread_mutex_unlock(&m->mutex);
	os_atomic_store_bool(&m->has_video, mp_decode_init(m, AVMEDIA_TYPE_VIDEO, m->hw));
	os_atomic_store_bool(&m->has_audio, mp_decode_init(m, AVMEDIA_TYPE_AUDIO, m->hw));

	if (!m->has_video && !m->has_audio) {
		blog(LOG_WARNING,
		     "MP: Could not initialize audio or video: "
		     "'%s'",
		     m->path);
		return false;
	}

	return true;
}

static void reset_ts(mp_media_t *m)
{
	m->base_ts += mp_media_get_base_pts(m);
	m->play_sys_ts = (int64_t)os_gettime_ns();
	m->start_ts = m->next_pts_ns = mp_media_get_next_min_pts(m);
	m->next_ns = 0;
}

/* A file can hold more than its header says: the duration in the header
 * can be too short (some editors write AVI files like that) or missing
 * (Matroska or WebM written to a pipe or by a live recorder). A Stinger
 * times its transition with the duration, so for it, measure the duration
 * up to the end of the file's last audio or video packet, and count the
 * video packets. This only demuxes (it does not decode), and stops after
 * MAX_MEASURE_BYTES. */
#define MAX_MEASURE_BYTES (1024LL * 1024LL * 1024LL)

static void mp_media_measure_duration(mp_media_t *m)
{
	int v_idx = m->has_video ? m->v.stream->index : -1;
	int a_idx = m->has_audio ? m->a.stream->index : -1;
	AVRational v_rate = m->has_video ? m->v.stream->avg_frame_rate : (AVRational){0, 1};
	int64_t end = AV_NOPTS_VALUE;
	int64_t frames = 0;

	AVFormatContext *fmt = avformat_alloc_context();
	if (!fmt)
		return;
	fmt->interrupt_callback.callback = interrupt_callback;
	fmt->interrupt_callback.opaque = m;

	if (avformat_open_input(&fmt, m->path, m->fmt->iformat, NULL) < 0)
		return;

	AVPacket *pkt = av_packet_alloc();
	while (pkt && av_read_frame(fmt, pkt) >= 0) {
		int idx = pkt->stream_index;
		int64_t ts = pkt->pts != AV_NOPTS_VALUE ? pkt->pts : pkt->dts;

		if ((idx == v_idx || idx == a_idx) && idx < (int)fmt->nb_streams && ts != AV_NOPTS_VALUE) {
			AVStream *st = fmt->streams[idx];
			int64_t duration = pkt->duration;

			if (idx == v_idx) {
				frames++;
				if (duration <= 0 && v_rate.num > 0 && v_rate.den > 0)
					duration = av_rescale_q(1, av_inv_q(v_rate), st->time_base);
			}
			if (duration < 0)
				duration = 0;

			int64_t pkt_end = av_rescale_q(ts + duration, st->time_base, AV_TIME_BASE_Q);
			if (end == AV_NOPTS_VALUE || pkt_end > end)
				end = pkt_end;
		}

		av_packet_unref(pkt);
		if (avio_tell(fmt->pb) > MAX_MEASURE_BYTES)
			break;
	}
	av_packet_free(&pkt);
	avformat_close_input(&fmt);

	int64_t start = m->start_time;
	pthread_mutex_lock(&m->mutex);
	if (end != AV_NOPTS_VALUE && end > start)
		m->measured_duration = end - start;
	m->measured_frames = frames;
	pthread_mutex_unlock(&m->mutex);
}

bool mp_media_init2(mp_media_t *m);
bool mp_media_init2(mp_media_t *m)
{
	if (!init_avformat(m)) {
		return false;
	}
	if (m->measure_duration)
		mp_media_measure_duration(m);
	return true;
}

static inline bool mp_media_thread(mp_media_t *m)
{
	os_set_thread_name("mp_media_thread");

	if (!mp_media_init2(m)) {
		return false;
	}
	if (!mp_media_reset(m)) {
		return false;
	}

	for (;;) {
		bool reset, kill, is_active, seek, pause, reset_time, preload_frame;
		int64_t seek_pos;
		bool timeout = false;

		pthread_mutex_lock(&m->mutex);
		is_active = m->active;
		pause = m->pause;
		pthread_mutex_unlock(&m->mutex);

		if (!is_active || pause) {
			if (os_sem_wait(m->sem) < 0)
				return false;
			if (pause)
				reset_ts(m);
		} else {
			timeout = mp_media_sleep(m);
		}

		pthread_mutex_lock(&m->mutex);

		reset = m->reset;
		kill = m->kill;
		m->reset = false;
		m->kill = false;

		preload_frame = m->preload_frame;
		pause = m->pause;
		seek_pos = m->seek_pos;
		seek = m->seek;
		reset_time = m->reset_ts;
		m->preload_frame = false;
		m->seek = false;
		m->reset_ts = false;

		pthread_mutex_unlock(&m->mutex);

		if (kill) {
			break;
		}
		if (reset) {
			mp_media_reset(m);
			continue;
		}

		if (seek) {
			m->seek_next_ts = true;
			/* seek_pos is a time of the media; the demuxer's
			 * timestamps count from the file's start time */
			seek_to(m, m->start_time + seek_pos, true);
			/* the seek frame is due now, not at the old next frame (#6564) */
			m->next_ns = 0;
			continue;
		}

		if (reset_time) {
			reset_ts(m);
			continue;
		}

		if (pause)
			continue;

		/* see note in mp_media_prepare_frames() for context on the
		 * pointer check */
		if (preload_frame && m->obsframe.data[0] && !is_active) {
			m->v_preload_cb(m->opaque, &m->obsframe);
		}

		/* frames are ready */
		if (is_active && !timeout) {
			if (m->has_video)
				mp_media_next_video(m, false);
			if (m->has_audio)
				mp_media_next_audio(m);

			if (!mp_media_prepare_frames(m))
				return false;
			if (mp_media_hold_last_frame(m))
				continue;
			if (mp_media_eof(m))
				continue;

			mp_media_calc_next_ns(m);
		}
	}

	return true;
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

static inline bool mp_media_init_internal(mp_media_t *m, const struct mp_media_info *info)
{
	if (pthread_mutex_init(&m->mutex, NULL) != 0) {
		blog(LOG_WARNING, "MP: Failed to init mutex");
		return false;
	}
	if (os_sem_init(&m->sem, 0) != 0) {
		blog(LOG_WARNING, "MP: Failed to init semaphore");
		return false;
	}
	if (os_event_init(&m->wake, OS_EVENT_TYPE_AUTO) != 0) {
		blog(LOG_WARNING, "MP: Failed to init wake event");
		return false;
	}

	m->path = info->path ? bstrdup(info->path) : NULL;
	m->format_name = info->format ? bstrdup(info->format) : NULL;
	m->hw = info->hardware_decoding;

	if (info->full_decode)
		return true;

	if (pthread_create(&m->thread, NULL, mp_media_thread_start, m) != 0) {
		blog(LOG_WARNING, "MP: Could not create media thread");
		return false;
	}

	m->thread_valid = true;
	return true;
}

bool mp_media_init(mp_media_t *media, const struct mp_media_info *info)
{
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
	media->speed = info->speed;
	media->request_preload = info->request_preload;
	media->is_local_file = info->is_local_file;
	/* the cache measures what it decodes */
	media->measure_duration = info->measure_duration && info->is_local_file && !info->full_decode;
	da_init(media->packet_pool);

	if (!info->is_local_file || media->speed < 1 || media->speed > 200)
		media->speed = 100;

	static bool initialized = false;
	if (!initialized) {
		avdevice_register_all();
		avformat_network_init();
		initialized = true;
	}

	if (!base_sys_ts)
		base_sys_ts = (int64_t)os_gettime_ns();

	if (!mp_media_init_internal(media, info)) {
		mp_media_free(media);
		return false;
	}

	return true;
}

static void mp_kill_thread(mp_media_t *m)
{
	if (m->thread_valid) {
		pthread_mutex_lock(&m->mutex);
		m->kill = true;
		pthread_mutex_unlock(&m->mutex);
		mp_media_wake(m);

		pthread_join(m->thread, NULL);
	}
}

void mp_media_free(mp_media_t *media)
{
	if (!media)
		return;

	mp_media_stop(media);
	mp_kill_thread(media);
	mp_decode_free(&media->v);
	mp_decode_free(&media->a);
	for (size_t i = 0; i < media->packet_pool.num; i++)
		av_packet_free(&media->packet_pool.array[i]);
	da_free(media->packet_pool);
	avformat_close_input(&media->fmt);
	pthread_mutex_destroy(&media->mutex);
	os_sem_destroy(media->sem);
	if (media->wake)
		os_event_destroy(media->wake);
	sws_freeContext(media->swscale);
	av_freep(&media->scale_pic[0]);
	bfree(media->path);
	bfree(media->format_name);
	bfree(media->ffmpeg_options);
	memset(media, 0, sizeof(*media));
	pthread_mutex_init_value(&media->mutex);
}

void mp_media_play(mp_media_t *m, bool loop, bool reconnecting)
{
	pthread_mutex_lock(&m->mutex);

	if (m->active)
		m->reset = true;

	/* A stop the thread has not handled yet still resets the media, but
	 * playback starts again, so it must not report that it stopped. */
	m->stopping = false;
	m->looping = loop;
	m->active = true;
	m->reconnecting = reconnecting;

	pthread_mutex_unlock(&m->mutex);

	mp_media_wake(m);
}

void mp_media_play_pause(mp_media_t *m, bool pause)
{
	pthread_mutex_lock(&m->mutex);
	if (m->active) {
		m->pause = pause;
		m->reset_ts = !pause;
	}
	pthread_mutex_unlock(&m->mutex);

	mp_media_wake(m);
}

void mp_media_preload_frame(mp_media_t *m)
{
	if (m->request_preload && m->thread_valid && m->v_preload_cb) {
		pthread_mutex_lock(&m->mutex);
		m->preload_frame = true;
		pthread_mutex_unlock(&m->mutex);
		mp_media_wake(m);
	}
}

void mp_media_stop(mp_media_t *m)
{
	pthread_mutex_lock(&m->mutex);
	if (m->active) {
		m->reset = true;
		m->active = false;
		m->stopping = true;
	}
	pthread_mutex_unlock(&m->mutex);

	mp_media_wake(m);
}

/* In milliseconds of the media, counted from the file's start time like the
 * duration and seeks: the decoded timestamps of an MPEG-TS file can start
 * anywhere. */
int64_t mp_media_get_current_time(mp_media_t *m)
{
	pthread_mutex_lock(&m->mutex);
	int64_t t = mp_media_get_base_pts(m) * (int64_t)m->speed / 100000000LL - m->start_time / 1000;
	pthread_mutex_unlock(&m->mutex);
	return t > 0 ? t : 0;
}

/* The header's duration, or the measured one where that is longer. A file
 * without a duration in its header (AV_NOPTS_VALUE) reports 0. Called with
 * m->mutex held: m->fmt is published under it (#6496), and the header values
 * with it; the context itself is not read, the media thread changes it
 * while reading packets (#6702). */
static int64_t media_duration_locked(const mp_media_t *m)
{
	if (!m->fmt)
		return 0;

	int64_t duration = m->header_duration;
	return m->measured_duration > duration ? m->measured_duration : duration;
}

int64_t mp_media_get_frames(mp_media_t *m)
{
	int64_t frames = 0;

	pthread_mutex_lock(&m->mutex);
	if (!m->fmt) {
		pthread_mutex_unlock(&m->mutex);
		return 0;
	}

	if (m->header_video_stream < 0) {
		pthread_mutex_unlock(&m->mutex);
		blog(LOG_WARNING, "MP: Getting number of frames failed: No "
				  "video stream in media file!");
		return 0;
	}

	int64_t nb_frames = m->header_nb_frames;
	AVRational avg_frame_rate = m->header_frame_rate;
	int64_t duration = media_duration_locked(m);
	int64_t measured_frames = m->measured_frames;
	pthread_mutex_unlock(&m->mutex);

	if (nb_frames > 0) {
		frames = nb_frames;
	} else {
		blog(LOG_DEBUG, "MP: nb_frames not set, estimating using frame "
				"rate and duration");
		frames = (int64_t)ceil((double)duration / (double)AV_TIME_BASE * (double)avg_frame_rate.num /
				       (double)avg_frame_rate.den);
	}

	return frames > measured_frames ? frames : measured_frames;
}

int64_t mp_media_get_duration(mp_media_t *m)
{
	pthread_mutex_lock(&m->mutex);
	int64_t duration = media_duration_locked(m);
	pthread_mutex_unlock(&m->mutex);
	return duration;
}

void mp_media_seek(mp_media_t *m, int64_t pos)
{
	pthread_mutex_lock(&m->mutex);
	if (m->active) {
		m->seek = true;
		m->seek_pos = pos * 1000;
	}
	pthread_mutex_unlock(&m->mutex);

	mp_media_wake(m);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef FIXED_1_0
#undef MAX_TS_VAR
#undef MAX_HOLD_NS
#undef MAX_LAG_NS
#undef RIST_PROTO
#undef MP_LIVE_PROBESIZE
#undef MP_LIVE_ANALYZE_DURATION_US
#undef MAX_MEASURE_BYTES
