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

#include "build/libobs-media.pch.h"

#define FIXED_1_0 (1 << 16)
#define VIDEO_SCALER_MAX_THREADS 4
#define VIDEO_SCALER_THREAD_MIN_PIXELS (1280ULL * 720ULL)
#define VIDEO_SCALER_THREAD_MIN_HEIGHT 256u

#if defined(LIBSWSCALE_VERSION_INT) && LIBSWSCALE_VERSION_INT >= AV_VERSION_INT(6, 4, 100)
#define VIDEO_SCALER_HAS_SWS_SCALE_FRAME 1
#else
#define VIDEO_SCALER_HAS_SWS_SCALE_FRAME 0
#endif

#if defined(LIBSWSCALE_VERSION_INT) && LIBSWSCALE_VERSION_INT >= AV_VERSION_INT(9, 0, 100)
#define VIDEO_SCALER_HAS_SWS_FRAME_SETUP 1
#else
#define VIDEO_SCALER_HAS_SWS_FRAME_SETUP 0
#endif

struct video_scaler {
	struct SwsContext *swscale;
	int src_height;
	size_t src_planes;
	int dst_heights[4];
	uint8_t *dst_pointers[4];
	int dst_linesizes[4];
#if VIDEO_SCALER_HAS_SWS_SCALE_FRAME
	AVFrame *src_frame;
	AVFrame *dst_frame;
	uint8_t dst_dummy_byte;
	bool use_frame_api;
#endif
};

static inline enum AVPixelFormat get_ffmpeg_video_format(enum video_format format)
{
	switch (format) {
	case VIDEO_FORMAT_I420:
		return AV_PIX_FMT_YUV420P;
	case VIDEO_FORMAT_NV12:
		return AV_PIX_FMT_NV12;
	case VIDEO_FORMAT_YUY2:
		return AV_PIX_FMT_YUYV422;
	case VIDEO_FORMAT_UYVY:
		return AV_PIX_FMT_UYVY422;
	case VIDEO_FORMAT_YVYU:
		return AV_PIX_FMT_YVYU422;
	case VIDEO_FORMAT_RGBA:
		return AV_PIX_FMT_RGBA;
	case VIDEO_FORMAT_BGRA:
		return AV_PIX_FMT_BGRA;
	case VIDEO_FORMAT_BGRX:
		return AV_PIX_FMT_BGRA;
	case VIDEO_FORMAT_Y800:
		return AV_PIX_FMT_GRAY8;
	case VIDEO_FORMAT_I444:
		return AV_PIX_FMT_YUV444P;
	case VIDEO_FORMAT_I412:
		return AV_PIX_FMT_YUV444P12LE;
	case VIDEO_FORMAT_BGR3:
		return AV_PIX_FMT_BGR24;
	case VIDEO_FORMAT_I422:
		return AV_PIX_FMT_YUV422P;
	case VIDEO_FORMAT_I210:
		return AV_PIX_FMT_YUV422P10LE;
	case VIDEO_FORMAT_I40A:
		return AV_PIX_FMT_YUVA420P;
	case VIDEO_FORMAT_I42A:
		return AV_PIX_FMT_YUVA422P;
	case VIDEO_FORMAT_YUVA:
		return AV_PIX_FMT_YUVA444P;
	case VIDEO_FORMAT_YA2L:
		return AV_PIX_FMT_YUVA444P12LE;
	case VIDEO_FORMAT_I010:
		return AV_PIX_FMT_YUV420P10LE;
	case VIDEO_FORMAT_P010:
		return AV_PIX_FMT_P010LE;
	case VIDEO_FORMAT_P216:
		return AV_PIX_FMT_P216LE;
	case VIDEO_FORMAT_P416:
		return AV_PIX_FMT_P416LE;
	case VIDEO_FORMAT_NONE:
	case VIDEO_FORMAT_AYUV:
	default:
		return AV_PIX_FMT_NONE;
	}
}

/* video-scaler-plan.c gives the swscale values as their values. */
_Static_assert(VIDEO_SCALER_SWS_FAST_BILINEAR == SWS_FAST_BILINEAR, "SWS_FAST_BILINEAR");
_Static_assert(VIDEO_SCALER_SWS_BILINEAR == SWS_BILINEAR, "SWS_BILINEAR");
_Static_assert(VIDEO_SCALER_SWS_BICUBIC == SWS_BICUBIC, "SWS_BICUBIC");
_Static_assert(VIDEO_SCALER_SWS_POINT == SWS_POINT, "SWS_POINT");
_Static_assert(VIDEO_SCALER_SWS_AREA == SWS_AREA, "SWS_AREA");
_Static_assert(VIDEO_SCALER_SWS_CS_ITU709 == SWS_CS_ITU709, "SWS_CS_ITU709");
_Static_assert(VIDEO_SCALER_SWS_CS_ITU601 == SWS_CS_ITU601, "SWS_CS_ITU601");
_Static_assert(VIDEO_SCALER_SWS_CS_BT2020 == SWS_CS_BT2020, "SWS_CS_BT2020");

static inline const int *get_ffmpeg_coeffs(enum video_colorspace cs)
{
	return sws_getCoefficients(video_scaler_sws_colorspace(cs));
}

static inline int video_scaler_select_threads(uint32_t src_w, uint32_t src_h, uint32_t dst_w, uint32_t dst_h,
					      int logical_cores)
{
	if (logical_cores <= 1)
		return 1;

	if (src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0)
		return 1;

	if (src_h < VIDEO_SCALER_THREAD_MIN_HEIGHT || dst_h < VIDEO_SCALER_THREAD_MIN_HEIGHT)
		return 1;

	const uint64_t src_pixels = (uint64_t)src_w * (uint64_t)src_h;
	const uint64_t dst_pixels = (uint64_t)dst_w * (uint64_t)dst_h;
	const uint64_t max_pixels = src_pixels > dst_pixels ? src_pixels : dst_pixels;
	if (max_pixels < VIDEO_SCALER_THREAD_MIN_PIXELS)
		return 1;

	return logical_cores > VIDEO_SCALER_MAX_THREADS ? VIDEO_SCALER_MAX_THREADS : logical_cores;
}

static inline size_t video_scaler_count_planes(const AVPixFmtDescriptor *desc)
{
	int max_plane = 0;
	for (int i = 0; i < desc->nb_components; i++) {
		if (desc->comp[i].plane > max_plane && desc->comp[i].plane < 4)
			max_plane = desc->comp[i].plane;
	}
	return (size_t)(max_plane + 1);
}

static inline bool video_scaler_apply_threads(struct SwsContext *sws, int threads)
{
	int ret = av_opt_set_int(sws, "threads", (int64_t)threads, 0);
	if (ret == AVERROR_OPTION_NOT_FOUND) {
		blog(LOG_DEBUG, "video_scaler_create: libswscale lacks 'threads' option, staying single-threaded");
		return false;
	}
	if (ret < 0) {
		blog(LOG_DEBUG, "video_scaler_create: failed to set swscale threads=%d (%d), staying single-threaded",
		     threads, ret);
		return false;
	}
	return true;
}

#if VIDEO_SCALER_HAS_SWS_SCALE_FRAME
static inline enum AVColorSpace video_scaler_av_colorspace(enum video_colorspace cs)
{
	switch (video_scaler_sws_colorspace(cs)) {
	case VIDEO_SCALER_SWS_CS_ITU601:
		return AVCOL_SPC_SMPTE170M;
	case VIDEO_SCALER_SWS_CS_BT2020:
		return AVCOL_SPC_BT2020_NCL;
	case VIDEO_SCALER_SWS_CS_ITU709:
	default:
		return AVCOL_SPC_BT709;
	}
}

static void video_scaler_noop_free(void *opaque, uint8_t *data)
{
	(void)opaque;
	(void)data;
}

static bool video_scaler_init_frames(struct video_scaler *scaler, enum AVPixelFormat format_src,
				     enum AVPixelFormat format_dst, const struct video_scale_info *src,
				     const struct video_scale_info *dst, int range_src, int range_dst)
{
	scaler->src_frame = av_frame_alloc();
	scaler->dst_frame = av_frame_alloc();
	if (!scaler->src_frame || !scaler->dst_frame)
		goto fail;

	/* A non-NULL writable buf[0] keeps sws_scale_frame() writing directly
	 * into the caller's or internal plane pointers without allocating its
	 * own output buffer on every frame. */
	scaler->dst_frame->buf[0] =
		av_buffer_create(&scaler->dst_dummy_byte, (size_t)1, video_scaler_noop_free, NULL, 0);
	if (!scaler->dst_frame->buf[0])
		goto fail;

	scaler->src_frame->format = format_src;
	scaler->src_frame->width = (int)src->width;
	scaler->src_frame->height = (int)src->height;
	scaler->src_frame->colorspace = video_scaler_av_colorspace(src->colorspace);
	scaler->src_frame->color_range = range_src ? AVCOL_RANGE_JPEG : AVCOL_RANGE_MPEG;

	scaler->dst_frame->format = format_dst;
	scaler->dst_frame->width = (int)dst->width;
	scaler->dst_frame->height = (int)dst->height;
	scaler->dst_frame->colorspace = video_scaler_av_colorspace(dst->colorspace);
	scaler->dst_frame->color_range = range_dst ? AVCOL_RANGE_JPEG : AVCOL_RANGE_MPEG;

	return true;

fail:
	av_frame_free(&scaler->src_frame);
	av_frame_free(&scaler->dst_frame);
	return false;
}
#endif

static bool video_scaler_run_sws(struct video_scaler *scaler, uint8_t *const dst_ptrs[4], const int dst_ls[4],
				 const uint8_t *const input[], const uint32_t in_linesize[])
{
#if VIDEO_SCALER_HAS_SWS_SCALE_FRAME
	if (scaler->use_frame_api) {
		for (size_t plane = 0; plane < 4; ++plane) {
			if (plane < scaler->src_planes) {
				if (in_linesize[plane] > (uint32_t)INT32_MAX) {
					blog(LOG_ERROR, "video_scaler_scale: input linesize overflow: %u",
					     in_linesize[plane]);
					return false;
				}
				scaler->src_frame->data[plane] = (uint8_t *)(uintptr_t)input[plane];
				scaler->src_frame->linesize[plane] = (int)in_linesize[plane];
			} else {
				scaler->src_frame->data[plane] = NULL;
				scaler->src_frame->linesize[plane] = 0;
			}
			scaler->dst_frame->data[plane] = dst_ptrs[plane];
			scaler->dst_frame->linesize[plane] = dst_ls[plane];
		}

		int ret = sws_scale_frame(scaler->swscale, scaler->dst_frame, scaler->src_frame);
		for (size_t plane = 0; plane < 4; ++plane) {
			scaler->src_frame->data[plane] = NULL;
			scaler->dst_frame->data[plane] = NULL;
		}
		if (ret < 0) {
			blog(LOG_ERROR, "video_scaler_scale: sws_scale_frame failed: %d", ret);
			return false;
		}
		return true;
	}
#endif

	int ret = sws_scale(scaler->swscale, input, (const int *)in_linesize, 0, scaler->src_height, dst_ptrs, dst_ls);
	if (ret <= 0) {
		blog(LOG_ERROR, "video_scaler_scale: sws_scale failed: %d", ret);
		return false;
	}
	return true;
}

int video_scaler_create(video_scaler_t **scaler_out, const struct video_scale_info *dst,
			const struct video_scale_info *src, enum video_scale_type type)
{
	enum AVPixelFormat format_src = get_ffmpeg_video_format(src->format);
	enum AVPixelFormat format_dst = get_ffmpeg_video_format(dst->format);
	int scale_type = video_scaler_sws_flags(type);
	const int *coeff_src = get_ffmpeg_coeffs(src->colorspace);
	const int *coeff_dst = get_ffmpeg_coeffs(dst->colorspace);
	int range_src = video_scaler_sws_range(src->range);
	int range_dst = video_scaler_sws_range(dst->range);
	const int threads =
		video_scaler_select_threads(src->width, src->height, dst->width, dst->height, os_get_logical_cores());
	struct video_scaler *scaler;
	int ret;

	if (!scaler_out)
		return VIDEO_SCALER_FAILED;

	if (format_src == AV_PIX_FMT_NONE || format_dst == AV_PIX_FMT_NONE)
		return VIDEO_SCALER_BAD_CONVERSION;

	const AVPixFmtDescriptor *src_desc = av_pix_fmt_desc_get(format_src);
	const AVPixFmtDescriptor *desc = av_pix_fmt_desc_get(format_dst);
	if (!src_desc || !desc)
		return VIDEO_SCALER_BAD_CONVERSION;

	scaler = bzalloc(sizeof(struct video_scaler));
	scaler->src_height = (int)src->height;
	scaler->src_planes = video_scaler_count_planes(src_desc);

	const int comp_planes[4] = {desc->comp[0].plane, desc->comp[1].plane, desc->comp[2].plane, desc->comp[3].plane};
	video_scaler_plane_heights(scaler->dst_heights, dst->height, comp_planes, &desc->log2_chroma_h);

	ret = av_image_alloc(scaler->dst_pointers, scaler->dst_linesizes, (int)dst->width, (int)dst->height, format_dst,
			     32);
	if (ret < 0) {
		blog(LOG_WARNING, "video_scaler_create: av_image_alloc failed: %d", ret);
		goto fail;
	}

	scaler->swscale = sws_alloc_context();
	if (!scaler->swscale) {
		blog(LOG_ERROR, "video_scaler_create: Could not create "
				"swscale");
		goto fail;
	}

#if VIDEO_SCALER_HAS_SWS_FRAME_SETUP
	/* FFmpeg 8.0+ (libswscale 9+): legacy sws_scale() ignores "threads",
	 * and sws_init_context() forces a slower legacy compatibility wrapper
	 * inside sws_scale_frame(). Using sws_frame_setup() + sws_scale_frame()
	 * runs the native slice-threaded SwsGraph while staying bit-exact with
	 * legacy sws_scale(). GRAY8 stays on legacy init so partial-range
	 * luma conversion matches sws_setColorspaceDetails() identically. */
	if (threads > 1 && format_src != AV_PIX_FMT_GRAY8 && format_dst != AV_PIX_FMT_GRAY8) {
		av_opt_set_int(scaler->swscale, "sws_flags", scale_type, 0);
		if (video_scaler_apply_threads(scaler->swscale, threads) &&
		    video_scaler_init_frames(scaler, format_src, format_dst, src, dst, range_src, range_dst)) {
			if (sws_frame_setup(scaler->swscale, scaler->dst_frame, scaler->src_frame) >= 0) {
				scaler->use_frame_api = true;
				*scaler_out = scaler;
				return VIDEO_SCALER_SUCCESS;
			}
			av_frame_free(&scaler->src_frame);
			av_frame_free(&scaler->dst_frame);
		}

		sws_freeContext(scaler->swscale);
		scaler->swscale = sws_alloc_context();
		if (!scaler->swscale) {
			blog(LOG_ERROR, "video_scaler_create: Could not create "
					"swscale");
			goto fail;
		}
	}
#endif

	av_opt_set_int(scaler->swscale, "sws_flags", scale_type, 0);
	av_opt_set_int(scaler->swscale, "srcw", (int64_t)src->width, 0);
	av_opt_set_int(scaler->swscale, "srch", (int64_t)src->height, 0);
	av_opt_set_int(scaler->swscale, "dstw", (int64_t)dst->width, 0);
	av_opt_set_int(scaler->swscale, "dsth", (int64_t)dst->height, 0);
	av_opt_set_int(scaler->swscale, "src_format", format_src, 0);
	av_opt_set_int(scaler->swscale, "dst_format", format_dst, 0);
	av_opt_set_int(scaler->swscale, "src_range", range_src, 0);
	av_opt_set_int(scaler->swscale, "dst_range", range_dst, 0);
#if VIDEO_SCALER_HAS_SWS_SCALE_FRAME && !VIDEO_SCALER_HAS_SWS_FRAME_SETUP
	/* FFmpeg 5.0-7.x: sws_init_context() creates slice contexts for
	 * "threads" > 1, which sws_scale_frame() dispatches in parallel. */
	const bool threaded_legacy = (threads > 1) && video_scaler_apply_threads(scaler->swscale, threads);
	if (!threaded_legacy)
		(void)video_scaler_apply_threads(scaler->swscale, 1);
#else
	(void)video_scaler_apply_threads(scaler->swscale, 1);
#endif
	if (sws_init_context(scaler->swscale, NULL, NULL) < 0) {
		blog(LOG_ERROR, "video_scaler_create: sws_init_context failed");
		goto fail;
	}

	ret = sws_setColorspaceDetails(scaler->swscale, coeff_src, range_src, coeff_dst, range_dst, 0, FIXED_1_0,
				       FIXED_1_0);
	if (ret < 0) {
		blog(LOG_DEBUG, "video_scaler_create: "
				"sws_setColorspaceDetails failed, ignoring");
	}

#if VIDEO_SCALER_HAS_SWS_SCALE_FRAME && !VIDEO_SCALER_HAS_SWS_FRAME_SETUP
	if (threaded_legacy &&
	    video_scaler_init_frames(scaler, format_src, format_dst, src, dst, range_src, range_dst)) {
		scaler->use_frame_api = true;
	}
#endif

	*scaler_out = scaler;
	return VIDEO_SCALER_SUCCESS;

fail:
	video_scaler_destroy(scaler);
	return VIDEO_SCALER_FAILED;
}

void video_scaler_destroy(video_scaler_t *scaler)
{
	if (scaler) {
#if VIDEO_SCALER_HAS_SWS_SCALE_FRAME
		av_frame_free(&scaler->src_frame);
		av_frame_free(&scaler->dst_frame);
#endif
		sws_freeContext(scaler->swscale);

		if (scaler->dst_pointers[0])
			av_freep(scaler->dst_pointers);

		bfree(scaler);
	}
}

bool video_scaler_scale(video_scaler_t *scaler, uint8_t *output[], const uint32_t out_linesize[],
			const uint8_t *const input[], const uint32_t in_linesize[])
{
	if (!scaler)
		return false;

	/* A frame laid out like the internal buffer (32-byte aligned planes,
	 * rows at least as long and a multiple of 32) takes the output
	 * directly: swscale's row writes then stay inside each row, as in the
	 * internal buffer, and the bytes are the same without the plane copy
	 * (#3192). */
	bool direct = true;
	uint8_t *out_pointers[4] = {0};
	int out_linesizes[4] = {0};
	for (size_t plane = 0; plane < 4; ++plane) {
		if (!scaler->dst_pointers[plane])
			continue;
		const uint32_t linesize = out_linesize[plane];
		if (!output[plane] || ((uintptr_t)output[plane] & 31) || (linesize & 31) ||
		    linesize < (uint32_t)scaler->dst_linesizes[plane] || linesize > INT32_MAX) {
			direct = false;
			break;
		}
		out_pointers[plane] = output[plane];
		out_linesizes[plane] = (int)linesize;
	}

	if (direct)
		return video_scaler_run_sws(scaler, out_pointers, out_linesizes, input, in_linesize);

	if (!video_scaler_run_sws(scaler, scaler->dst_pointers, scaler->dst_linesizes, input, in_linesize))
		return false;

	for (size_t plane = 0; plane < 4; ++plane) {
		if (!scaler->dst_pointers[plane])
			continue;

		const size_t scaled_linesize = (size_t)scaler->dst_linesizes[plane];
		const size_t plane_linesize = out_linesize[plane];
		uint8_t *dst = output[plane];
		const uint8_t *src = scaler->dst_pointers[plane];
		const size_t height = (size_t)scaler->dst_heights[plane];
		size_t size;
		if (video_scaler_plane_copy(scaled_linesize, plane_linesize, height, &size)) {
			memcpy(dst, src, size);
		} else {
			for (size_t y = 0; y < height; y++) {
				memcpy(dst, src, size);
				dst += plane_linesize;
				src += scaled_linesize;
			}
		}
	}

	return true;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef FIXED_1_0
#undef VIDEO_SCALER_MAX_THREADS
#undef VIDEO_SCALER_THREAD_MIN_PIXELS
#undef VIDEO_SCALER_THREAD_MIN_HEIGHT
#undef VIDEO_SCALER_HAS_SWS_SCALE_FRAME
#undef VIDEO_SCALER_HAS_SWS_FRAME_SETUP
