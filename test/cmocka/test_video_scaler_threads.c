/* Multi-threaded sws_scale verification for video_scaler_create/scale/destroy
 * (#6563, Refs #6559):
 * - Large frames (>= 720p, height >= 256) on multi-core hosts configure a
 *   bounded slice thread count in [2, 4] (min(os_get_logical_cores(), 4)) on
 *   the underlying SwsContext.
 * - Small frames (< 720p) and thin degenerate frames (height < 256) stay
 *   single-threaded (threads == 1) to avoid thread-pool wake overhead.
 * - Output matches a single-threaded legacy sws_scale reference bit-for-bit
 *   across formats (BGRA->NV12, RGBA->I420, NV12->BGRA, BGRA->P010,
 *   BGRA->Y800), resolutions (tiny/odd/small/720p/1080p/1080x1920/4K),
 *   colorspaces/ranges, and both aligned direct (#3192) and padded copy paths.
 * - Repeated create/scale/destroy cycles leave no leaks under ASan/UBSan. */

#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>
#include <cmocka.h>

#include <libavutil/imgutils.h>
#include <libavutil/opt.h>
#include <libavutil/pixdesc.h>
#include <libswscale/swscale.h>

#include <media-io/video-scaler.h>
#include <util/bmem.h>
#include <util/platform.h>

#define EXPECTED_MAX_THREADS 4

static int expected_large_threads(void)
{
	const int cores = os_get_logical_cores();
	if (cores <= 1)
		return 1;
	return cores > EXPECTED_MAX_THREADS ? EXPECTED_MAX_THREADS : cores;
}

static enum AVPixelFormat to_av_pix_fmt(enum video_format format)
{
	switch (format) {
	case VIDEO_FORMAT_I420:
		return AV_PIX_FMT_YUV420P;
	case VIDEO_FORMAT_NV12:
		return AV_PIX_FMT_NV12;
	case VIDEO_FORMAT_RGBA:
		return AV_PIX_FMT_RGBA;
	case VIDEO_FORMAT_BGRA:
		return AV_PIX_FMT_BGRA;
	case VIDEO_FORMAT_Y800:
		return AV_PIX_FMT_GRAY8;
	case VIDEO_FORMAT_P010:
		return AV_PIX_FMT_P010LE;
	default:
		return AV_PIX_FMT_NONE;
	}
}

static int to_sws_cs(enum video_colorspace cs)
{
	switch (cs) {
	case VIDEO_CS_601:
		return SWS_CS_ITU601;
	case VIDEO_CS_2100_PQ:
	case VIDEO_CS_2100_HLG:
		return SWS_CS_BT2020;
	default:
		return SWS_CS_ITU709;
	}
}

static int to_sws_flags(enum video_scale_type type)
{
	switch (type) {
	case VIDEO_SCALE_POINT:
		return SWS_POINT;
	case VIDEO_SCALE_BICUBIC:
		return SWS_BICUBIC;
	case VIDEO_SCALE_DEFAULT:
	case VIDEO_SCALE_FAST_BILINEAR:
	default:
		return SWS_FAST_BILINEAR;
	}
}

static int64_t query_scaler_threads(const video_scaler_t *scaler)
{
	/* struct SwsContext *swscale is the initial member of struct video_scaler. */
	struct SwsContext *sws = *(struct SwsContext *const *)scaler;
	assert_non_null(sws);
	int64_t threads = -1;
	int ret = av_opt_get_int(sws, "threads", 0, &threads);
	assert_int_equal(ret, 0);
	return threads;
}

static void check_thread_count(uint32_t src_w, uint32_t src_h, uint32_t dst_w, uint32_t dst_h, int64_t expected)
{
	const struct video_scale_info src = {VIDEO_FORMAT_BGRA, src_w, src_h, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	const struct video_scale_info dst = {VIDEO_FORMAT_NV12, dst_w, dst_h, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	video_scaler_t *scaler = NULL;
	assert_int_equal(video_scaler_create(&scaler, &dst, &src, VIDEO_SCALE_BICUBIC), VIDEO_SCALER_SUCCESS);

	const int64_t got = query_scaler_threads(scaler);
	if (got != expected) {
		fprintf(stderr, "%ux%u -> %ux%u: SwsContext threads=%lld, expected %lld (logical_cores=%d)\n", src_w,
			src_h, dst_w, dst_h, (long long)got, (long long)expected, os_get_logical_cores());
		video_scaler_destroy(scaler);
		fail();
	}

	video_scaler_destroy(scaler);
}

static void large_frames_enable_bounded_sws_threads(void **state)
{
	(void)state;
	const int64_t expected = (int64_t)expected_large_threads();

	check_thread_count(1280, 720, 1280, 720, expected);
	check_thread_count(720, 1280, 720, 1280, expected);
	check_thread_count(1920, 1080, 1920, 1080, expected);
	check_thread_count(1080, 1920, 1080, 1920, expected);
	check_thread_count(3840, 2160, 3840, 2160, expected);
	check_thread_count(3840, 2160, 1920, 1080, expected);
	check_thread_count(1920, 1080, 1280, 720, expected);
}

static void small_and_degenerate_frames_stay_single_threaded(void **state)
{
	(void)state;

	check_thread_count(64, 64, 64, 64, 1);
	check_thread_count(17, 13, 17, 13, 1);
	check_thread_count(160, 90, 160, 90, 1);
	check_thread_count(320, 180, 320, 180, 1);
	check_thread_count(640, 360, 640, 360, 1);
	check_thread_count(1279, 720, 1279, 720, 1);
	check_thread_count(4096, 64, 4096, 64, 1);
	check_thread_count(4096, 255, 4096, 255, 1);
}

struct plane_buf {
	uint8_t *data[4];
	uint32_t linesize[4];
	int row_bytes[4];
	int heights[4];
	int num_planes;
};

static void plane_buf_alloc(struct plane_buf *buf, enum AVPixelFormat fmt, uint32_t w, uint32_t h, uint32_t extra)
{
	memset(buf, 0, sizeof(*buf));
	const AVPixFmtDescriptor *desc = av_pix_fmt_desc_get(fmt);
	assert_non_null(desc);

	int max_plane = 0;
	for (int c = 0; c < desc->nb_components; c++) {
		if (desc->comp[c].plane > max_plane)
			max_plane = desc->comp[c].plane;
	}
	buf->num_planes = max_plane + 1;

	for (int p = 0; p < buf->num_planes; p++) {
		const int rb = av_image_get_linesize(fmt, (int)w, p);
		assert_true(rb > 0);
		const uint32_t aligned = (((uint32_t)rb + 31u) & ~31u) + extra;
		const int ph = (p == 1 || p == 2) ? (int)((h + (1u << desc->log2_chroma_h) - 1u) >> desc->log2_chroma_h)
						  : (int)h;
		buf->row_bytes[p] = rb;
		buf->linesize[p] = aligned;
		buf->heights[p] = ph;
		const size_t bytes = (size_t)aligned * (size_t)ph + 64u;
		buf->data[p] = bmalloc(bytes);
		assert_non_null(buf->data[p]);
		memset(buf->data[p], 0xa5, bytes);
	}
}

static void plane_buf_fill_pattern(struct plane_buf *buf, uint32_t seed)
{
	uint32_t idx = seed;
	for (int p = 0; p < buf->num_planes; p++) {
		for (int y = 0; y < buf->heights[p]; y++) {
			uint8_t *row = buf->data[p] + (size_t)y * (size_t)buf->linesize[p];
			for (int x = 0; x < buf->row_bytes[p]; x++) {
				row[x] = (uint8_t)(((idx++) * 2654435761u) >> 24);
			}
		}
	}
}

static void plane_buf_free(struct plane_buf *buf)
{
	for (int p = 0; p < 4; p++) {
		bfree(buf->data[p]);
		buf->data[p] = NULL;
	}
}

static void check_parity_case(const char *label, const struct video_scale_info *src, const struct video_scale_info *dst,
			      enum video_scale_type type)
{
	const enum AVPixelFormat av_src = to_av_pix_fmt(src->format);
	const enum AVPixelFormat av_dst = to_av_pix_fmt(dst->format);
	assert_int_not_equal(av_src, AV_PIX_FMT_NONE);
	assert_int_not_equal(av_dst, AV_PIX_FMT_NONE);

	struct plane_buf in_buf, ref_buf, direct_buf, copied_buf;
	plane_buf_alloc(&in_buf, av_src, src->width, src->height, 0);
	plane_buf_fill_pattern(&in_buf, src->width ^ (dst->height << 3));
	plane_buf_alloc(&ref_buf, av_dst, dst->width, dst->height, 0);
	plane_buf_alloc(&direct_buf, av_dst, dst->width, dst->height, 0);
	plane_buf_alloc(&copied_buf, av_dst, dst->width, dst->height, 16);

	/* Single-threaded reference via legacy sws_scale with threads = 1. */
	struct SwsContext *ref_ctx = sws_alloc_context();
	assert_non_null(ref_ctx);
	const int range_src = src->range == VIDEO_RANGE_FULL ? 1 : 0;
	const int range_dst = dst->range == VIDEO_RANGE_FULL ? 1 : 0;
	av_opt_set_int(ref_ctx, "sws_flags", to_sws_flags(type), 0);
	av_opt_set_int(ref_ctx, "srcw", (int64_t)src->width, 0);
	av_opt_set_int(ref_ctx, "srch", (int64_t)src->height, 0);
	av_opt_set_int(ref_ctx, "dstw", (int64_t)dst->width, 0);
	av_opt_set_int(ref_ctx, "dsth", (int64_t)dst->height, 0);
	av_opt_set_int(ref_ctx, "src_format", av_src, 0);
	av_opt_set_int(ref_ctx, "dst_format", av_dst, 0);
	av_opt_set_int(ref_ctx, "src_range", range_src, 0);
	av_opt_set_int(ref_ctx, "dst_range", range_dst, 0);
	av_opt_set_int(ref_ctx, "threads", 1, 0);
	assert_true(sws_init_context(ref_ctx, NULL, NULL) >= 0);
	sws_setColorspaceDetails(ref_ctx, sws_getCoefficients(to_sws_cs(src->colorspace)), range_src,
				 sws_getCoefficients(to_sws_cs(dst->colorspace)), range_dst, 0, 1 << 16, 1 << 16);

	const uint8_t *in_ptrs[4] = {in_buf.data[0], in_buf.data[1], in_buf.data[2], in_buf.data[3]};
	int in_ls_i[4] = {(int)in_buf.linesize[0], (int)in_buf.linesize[1], (int)in_buf.linesize[2],
			  (int)in_buf.linesize[3]};
	int ref_ls_i[4] = {(int)ref_buf.linesize[0], (int)ref_buf.linesize[1], (int)ref_buf.linesize[2],
			   (int)ref_buf.linesize[3]};
	int ref_h = sws_scale(ref_ctx, in_ptrs, in_ls_i, 0, (int)src->height, ref_buf.data, ref_ls_i);
	assert_int_equal(ref_h, (int)dst->height);
	sws_freeContext(ref_ctx);

	video_scaler_t *scaler = NULL;
	assert_int_equal(video_scaler_create(&scaler, dst, src, type), VIDEO_SCALER_SUCCESS);
	assert_true(video_scaler_scale(scaler, direct_buf.data, direct_buf.linesize, in_ptrs, in_buf.linesize));
	assert_true(video_scaler_scale(scaler, copied_buf.data, copied_buf.linesize, in_ptrs, in_buf.linesize));

	for (int p = 0; p < ref_buf.num_planes; p++) {
		for (int y = 0; y < ref_buf.heights[p]; y++) {
			const uint8_t *ref_row = ref_buf.data[p] + (size_t)y * (size_t)ref_buf.linesize[p];
			const uint8_t *dir_row = direct_buf.data[p] + (size_t)y * (size_t)direct_buf.linesize[p];
			const uint8_t *cpy_row = copied_buf.data[p] + (size_t)y * (size_t)copied_buf.linesize[p];
			if (memcmp(ref_row, dir_row, (size_t)ref_buf.row_bytes[p]) != 0) {
				fprintf(stderr, "%s: direct path mismatch at plane %d row %d\n", label, p, y);
				video_scaler_destroy(scaler);
				plane_buf_free(&in_buf);
				plane_buf_free(&ref_buf);
				plane_buf_free(&direct_buf);
				plane_buf_free(&copied_buf);
				fail();
			}
			if (memcmp(ref_row, cpy_row, (size_t)ref_buf.row_bytes[p]) != 0) {
				fprintf(stderr, "%s: copy path mismatch at plane %d row %d\n", label, p, y);
				video_scaler_destroy(scaler);
				plane_buf_free(&in_buf);
				plane_buf_free(&ref_buf);
				plane_buf_free(&direct_buf);
				plane_buf_free(&copied_buf);
				fail();
			}
		}
	}

	video_scaler_destroy(scaler);
	plane_buf_free(&in_buf);
	plane_buf_free(&ref_buf);
	plane_buf_free(&direct_buf);
	plane_buf_free(&copied_buf);
}

static void exact_parity_across_formats_and_sizes(void **state)
{
	(void)state;

	/* Small & tiny odd frames (stay single-threaded) */
	const struct video_scale_info s160 = {VIDEO_FORMAT_BGRA, 160, 90, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	const struct video_scale_info d160 = {VIDEO_FORMAT_NV12, 160, 90, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	check_parity_case("160x90 BGRA->NV12", &s160, &d160, VIDEO_SCALE_BICUBIC);

	const struct video_scale_info s17 = {VIDEO_FORMAT_BGRA, 17, 14, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	const struct video_scale_info d17 = {VIDEO_FORMAT_NV12, 17, 14, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	check_parity_case("17x14 odd-width BGRA->NV12", &s17, &d17, VIDEO_SCALE_BICUBIC);

	const struct video_scale_info s17_odd = {VIDEO_FORMAT_BGRA, 17, 13, VIDEO_RANGE_FULL, VIDEO_CS_709};
	const struct video_scale_info d17_odd = {VIDEO_FORMAT_RGBA, 17, 13, VIDEO_RANGE_FULL, VIDEO_CS_709};
	check_parity_case("17x13 odd BGRA->RGBA", &s17_odd, &d17_odd, VIDEO_SCALE_BICUBIC);

	/* 720p, 1080p, vertical 1080x1920, large odd, 4K, and downscale (multi-threaded) */
	const struct video_scale_info s720 = {VIDEO_FORMAT_BGRA, 1280, 720, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	const struct video_scale_info d720 = {VIDEO_FORMAT_NV12, 1280, 720, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	check_parity_case("720p BGRA->NV12", &s720, &d720, VIDEO_SCALE_BICUBIC);

	const struct video_scale_info s1080 = {VIDEO_FORMAT_BGRA, 1920, 1080, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	const struct video_scale_info d1080 = {VIDEO_FORMAT_NV12, 1920, 1080, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	check_parity_case("1080p BGRA->NV12 bicubic", &s1080, &d1080, VIDEO_SCALE_BICUBIC);
	check_parity_case("1080p BGRA->NV12 fast_bilinear", &s1080, &d1080, VIDEO_SCALE_FAST_BILINEAR);
	check_parity_case("1080p->720p BGRA->NV12", &s1080, &d720, VIDEO_SCALE_BICUBIC);

	const struct video_scale_info s_vert = {VIDEO_FORMAT_BGRA, 1080, 1920, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	const struct video_scale_info d_vert = {VIDEO_FORMAT_NV12, 1080, 1920, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	check_parity_case("1080x1920 BGRA->NV12", &s_vert, &d_vert, VIDEO_SCALE_BICUBIC);

	const struct video_scale_info s_odd = {VIDEO_FORMAT_BGRA, 1281, 722, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	const struct video_scale_info d_odd = {VIDEO_FORMAT_NV12, 1281, 722, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	check_parity_case("1281x722 odd-width BGRA->NV12", &s_odd, &d_odd, VIDEO_SCALE_BICUBIC);

	const struct video_scale_info s_odd_rgb = {VIDEO_FORMAT_BGRA, 1281, 721, VIDEO_RANGE_FULL, VIDEO_CS_709};
	const struct video_scale_info d_odd_rgb = {VIDEO_FORMAT_RGBA, 1281, 721, VIDEO_RANGE_FULL, VIDEO_CS_709};
	check_parity_case("1281x721 odd BGRA->RGBA", &s_odd_rgb, &d_odd_rgb, VIDEO_SCALE_BICUBIC);

	/* RGBA -> I420 with range + colorspace conversion */
	const struct video_scale_info s_rgba = {VIDEO_FORMAT_RGBA, 1920, 1080, VIDEO_RANGE_FULL, VIDEO_CS_709};
	const struct video_scale_info d_i420 = {VIDEO_FORMAT_I420, 1920, 1080, VIDEO_RANGE_PARTIAL, VIDEO_CS_601};
	check_parity_case("1080p RGBA->I420 709F->601P", &s_rgba, &d_i420, VIDEO_SCALE_BICUBIC);

	/* NV12 -> BGRA */
	const struct video_scale_info s_nv12 = {VIDEO_FORMAT_NV12, 1920, 1080, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	const struct video_scale_info d_bgra = {VIDEO_FORMAT_BGRA, 1920, 1080, VIDEO_RANGE_FULL, VIDEO_CS_709};
	check_parity_case("1080p NV12->BGRA", &s_nv12, &d_bgra, VIDEO_SCALE_BICUBIC);

	/* 10-bit P010 BT.2020 */
	const struct video_scale_info s_hdr = {VIDEO_FORMAT_BGRA, 1920, 1080, VIDEO_RANGE_PARTIAL, VIDEO_CS_2100_PQ};
	const struct video_scale_info d_p010 = {VIDEO_FORMAT_P010, 1920, 1080, VIDEO_RANGE_PARTIAL, VIDEO_CS_2100_PQ};
	check_parity_case("1080p BGRA->P010 BT2020", &s_hdr, &d_p010, VIDEO_SCALE_BICUBIC);

	/* GRAY8 (Y800) keeps exact partial-range parity */
	const struct video_scale_info d_y800 = {VIDEO_FORMAT_Y800, 1920, 1080, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	check_parity_case("1080p BGRA->Y800", &s1080, &d_y800, VIDEO_SCALE_BICUBIC);

	/* 4K same-size, 4K->1080p downscale, and 4K NV12->BGRA */
	const struct video_scale_info s4k = {VIDEO_FORMAT_BGRA, 3840, 2160, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	const struct video_scale_info d4k = {VIDEO_FORMAT_NV12, 3840, 2160, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	check_parity_case("4K BGRA->NV12", &s4k, &d4k, VIDEO_SCALE_BICUBIC);
	check_parity_case("4K->1080p BGRA->NV12", &s4k, &d1080, VIDEO_SCALE_BICUBIC);

	const struct video_scale_info s4k_nv12 = {VIDEO_FORMAT_NV12, 3840, 2160, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
	const struct video_scale_info d4k_bgra = {VIDEO_FORMAT_BGRA, 3840, 2160, VIDEO_RANGE_FULL, VIDEO_CS_709};
	check_parity_case("4K NV12->BGRA", &s4k_nv12, &d4k_bgra, VIDEO_SCALE_BICUBIC);
}

static void repeated_create_scale_destroy_lifecycle(void **state)
{
	(void)state;

	const struct {
		uint32_t w;
		uint32_t h;
	} sizes[] = {
		{320, 180},
		{1280, 720},
		{1920, 1080},
		{1080, 1920},
	};

	const long before_allocs = bnum_allocs();
	for (size_t iter = 0; iter < 8; iter++) {
		const uint32_t w = sizes[iter % (sizeof(sizes) / sizeof(sizes[0]))].w;
		const uint32_t h = sizes[iter % (sizeof(sizes) / sizeof(sizes[0]))].h;
		const struct video_scale_info src = {VIDEO_FORMAT_BGRA, w, h, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};
		const struct video_scale_info dst = {VIDEO_FORMAT_NV12, w, h, VIDEO_RANGE_PARTIAL, VIDEO_CS_709};

		struct plane_buf in_buf, out_buf;
		plane_buf_alloc(&in_buf, AV_PIX_FMT_BGRA, w, h, 0);
		plane_buf_fill_pattern(&in_buf, (uint32_t)iter);
		plane_buf_alloc(&out_buf, AV_PIX_FMT_NV12, w, h, 0);

		video_scaler_t *scaler = NULL;
		assert_int_equal(video_scaler_create(&scaler, &dst, &src, VIDEO_SCALE_BICUBIC), VIDEO_SCALER_SUCCESS);

		/* Single-element input array mirrors callers like test_video_scaler_direct. */
		const uint8_t *in_one[1] = {in_buf.data[0]};
		const uint32_t in_ls_one[1] = {in_buf.linesize[0]};
		uint8_t *out_two[2] = {out_buf.data[0], out_buf.data[1]};
		const uint32_t out_ls_two[2] = {out_buf.linesize[0], out_buf.linesize[1]};

		for (int frame = 0; frame < 3; frame++) {
			assert_true(video_scaler_scale(scaler, out_two, out_ls_two, in_one, in_ls_one));
		}

		video_scaler_destroy(scaler);
		plane_buf_free(&in_buf);
		plane_buf_free(&out_buf);
	}
	assert_int_equal(bnum_allocs(), before_allocs);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(large_frames_enable_bounded_sws_threads),
		cmocka_unit_test(small_and_degenerate_frames_stay_single_threaded),
		cmocka_unit_test(exact_parity_across_formats_and_sizes),
		cmocka_unit_test(repeated_create_scale_destroy_lifecycle),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
