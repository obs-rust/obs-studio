#include "shared/obs-tiny-nv12-scale/build/tiny-nv12-scale.pch.h"

void nv12_scale_init(nv12_scale_t *s, enum target_format format, int dst_cx, int dst_cy, int src_cx, int src_cy)
{
	s->format = format;

	s->src_cx = src_cx;
	s->src_cy = src_cy;

	s->dst_cx = dst_cx;
	s->dst_cy = dst_cy;
}

/* At coordinate i, pos and error are the quotient and remainder of
 * i * src / dst. A truncated fixed-point step can land one pixel early.
 * Dimensions are positive ints, so adding two remainders fits unsigned. */
struct nv12_axis {
	unsigned pos, error, step, remainder, denominator;
};

static inline struct nv12_axis nv12_axis_init(unsigned src, unsigned dst)
{
	struct nv12_axis axis = {0, 0, src / dst, src % dst, dst};
	return axis;
}

static inline unsigned nv12_next(struct nv12_axis *axis)
{
	unsigned pos = axis->pos;
	axis->error += axis->remainder;
	unsigned carry = axis->error >= axis->denominator;
	axis->error -= carry ? axis->denominator : 0;
	axis->pos += axis->step + carry;
	return pos;
}

#ifdef NV12_SSE2
/* Keep every other Y byte or every other UV pair for exact 2:1 reduction. */
static inline __m128i nv12_half_y(const uint8_t *src)
{
	__m128i mask = _mm_set1_epi16(255);
	__m128i a = _mm_loadu_si128((const __m128i *)src);
	__m128i b = _mm_loadu_si128((const __m128i *)(src + 16));
	return _mm_packus_epi16(_mm_and_si128(a, mask), _mm_and_si128(b, mask));
}

static inline __m128i nv12_half_uv(const uint8_t *src)
{
	__m128i a = _mm_loadu_si128((const __m128i *)src);
	__m128i b = _mm_loadu_si128((const __m128i *)(src + 16));
	/* Sign extend the low word before signed packing to retain all 16 bits. */
	return _mm_packs_epi32(_mm_srai_epi32(_mm_slli_epi32(a, 16), 16), _mm_srai_epi32(_mm_slli_epi32(b, 16), 16));
}
#endif

/* Contiguous and 2:1 rows share the same packing operations. */
static inline void nv12_row(uint8_t *dst, const uint8_t *y, const uint8_t *uv, int width, int stride)
{
	int x = 0;
#ifdef NV12_SSE2
#ifdef __AVX2__
	if (uv && stride == 1) {
		for (; x <= width - 32; x += 32) {
			__m256i a = _mm256_loadu_si256((const __m256i *)(y + x));
			__m256i b = _mm256_loadu_si256((const __m256i *)(uv + x));
			__m256i lo = _mm256_unpacklo_epi8(a, b);
			__m256i hi = _mm256_unpackhi_epi8(a, b);
			_mm256_storeu_si256((__m256i *)(dst + 2 * x), _mm256_permute2x128_si256(lo, hi, 0x20));
			_mm256_storeu_si256((__m256i *)(dst + 2 * x + 32), _mm256_permute2x128_si256(lo, hi, 0x31));
		}
	}
#endif
	for (; x <= width - 16; x += 16) {
		__m128i a = stride == 2 ? nv12_half_y(y + 2 * x) : _mm_loadu_si128((const __m128i *)(y + x));
		if (uv) {
			__m128i b = stride == 2 ? nv12_half_uv(uv + 2 * x) : _mm_loadu_si128((const __m128i *)(uv + x));
			_mm_storeu_si128((__m128i *)(dst + 2 * x), _mm_unpacklo_epi8(a, b));
			_mm_storeu_si128((__m128i *)(dst + 2 * x + 16), _mm_unpackhi_epi8(a, b));
		} else {
			_mm_storeu_si128((__m128i *)(dst + x), a);
		}
	}
#endif
	for (; x < width; x++) {
		dst[uv ? 2 * x : x] = y[x * stride];
		if (uv)
			dst[2 * x + 1] = uv[(x & ~1) * stride + (x & 1)];
	}
}

static inline void nv12_chroma(uint8_t *dst, uint8_t *v, const uint8_t *uv, int width, int stride)
{
	int x = 0;
#ifdef NV12_SSE2
	if (v && stride == 1) {
		const __m128i mask = _mm_set1_epi16(255);
		for (; x <= width - 32; x += 32) {
			__m128i a = _mm_loadu_si128((const __m128i *)(uv + x));
			__m128i b = _mm_loadu_si128((const __m128i *)(uv + x + 16));
			__m128i u8 = _mm_packus_epi16(_mm_and_si128(a, mask), _mm_and_si128(b, mask));
			__m128i v8 = _mm_packus_epi16(_mm_srli_epi16(a, 8), _mm_srli_epi16(b, 8));
			_mm_storeu_si128((__m128i *)(dst + x / 2), u8);
			_mm_storeu_si128((__m128i *)(v + x / 2), v8);
		}
	}
	for (; x <= width - 16; x += 16) {
		__m128i pairs = stride == 2 ? nv12_half_uv(uv + 2 * x) : _mm_loadu_si128((const __m128i *)(uv + x));
		if (v) {
			__m128i u8 = _mm_and_si128(pairs, _mm_set1_epi16(255));
			__m128i v8 = _mm_srli_epi16(pairs, 8);
			_mm_storel_epi64((__m128i *)(dst + x / 2), _mm_packus_epi16(u8, u8));
			_mm_storel_epi64((__m128i *)(v + x / 2), _mm_packus_epi16(v8, v8));
		} else {
			_mm_storeu_si128((__m128i *)(dst + x), pairs);
		}
	}
#endif
	for (; x < width; x += 2) {
		dst[v ? x / 2 : x] = uv[x * stride];
		if (v)
			v[x / 2] = uv[x * stride + 1];
		else
			dst[x + 1] = uv[x * stride + 1];
	}
}

void nv12_do_scale(nv12_scale_t *s, uint8_t *dst, const uint8_t *src)
{
	const int sw = s->src_cx, sh = s->src_cy;
	const int dw = s->dst_cx, dh = s->dst_cy;
	const bool packed = s->format == TARGET_FORMAT_YUY2;
	const bool planar = s->format == TARGET_FORMAT_I420;
	if (sw <= 0 || sh <= 0 || dw <= 0 || dh <= 0 || (packed && (dw < 2 || dh < 2)))
		return;

	const size_t size = (size_t)dw * dh;
	const uint8_t *uv = src + (size_t)sw * sh;
	if (sw == dw && sh == dh && !packed) {
		if (planar) {
			memcpy(dst, src, size);
			nv12_chroma(dst + size, dst + size + size / 4, uv, (int)(size / 4 * 2), 1);
		} else {
			memcpy(dst, src, size * 3 / 2);
		}
		return;
	}

	/* Bound scratch space independently of frame size. The chroma map is
	 * indexed by pair, even for packed YUY2, which repeats UV on two rows. */
	enum { block = 2048 };
	unsigned luma[block], chroma[block / 2];
	struct nv12_axis horizontal = nv12_axis_init(sw, dw);
	struct nv12_axis pairs = packed ? nv12_axis_init(sw / 2, dw / 2) : horizontal;
	struct nv12_axis vertical = nv12_axis_init(sh, dh);
	struct nv12_axis lines = packed ? nv12_axis_init(sh / 2, dh / 2) : vertical;
	const int stride = sw == dw ? 1 : (sw % 2 == 0 && sw / 2 == dw && dw % 2 == 0 ? 2 : 0);

	for (int start = 0; start < dw;) {
		int width = dw - start < block ? dw - start : block;
		if (!stride) {
			for (int x = 0; x < width; x++)
				luma[x] = nv12_next(&horizontal);
			for (int x = 0; x < width; x += 2)
				chroma[x / 2] = 2 * nv12_next(&pairs);
		}

		struct nv12_axis rows = vertical, uv_rows = lines;
		const uint8_t *uv_row = uv;
		for (int y = 0; y < dh; y++) {
			const uint8_t *row = src + (size_t)nv12_next(&rows) * sw;
			uint8_t *out = dst + ((size_t)y * dw + start) * (packed ? 2 : 1);
			if (packed && !(y & 1))
				uv_row = uv + (size_t)nv12_next(&uv_rows) * sw;

			if (stride == 1 && !packed) {
				memcpy(out, row + start, width);
			} else if (stride) {
				nv12_row(out, row + start * stride, packed ? uv_row + start * stride : NULL, width,
					 stride);
			} else if (packed) {
				/* The original UV flip carries across odd-width rows. */
				const int flip = y & dw & 1;
				for (int x = 0; x < width; x++) {
					out[2 * x] = row[luma[x]];
					out[2 * x + 1] = uv_row[chroma[x / 2] + ((x & 1) ^ flip)];
				}
			} else {
				for (int x = 0; x < width; x++)
					out[x] = row[luma[x]];
			}
		}

		/* Only complete UV pairs contribute to a scaled chroma row. */
		const int uv_width = width / 2 * 2;
		for (int y = 0; !packed && y < dh / 2; y++) {
			const uint8_t *row = uv + (size_t)nv12_next(&uv_rows) * sw;
			size_t offset = (size_t)y * (dw / 2) + start / 2;
			uint8_t *out = dst + size + offset * (planar ? 1 : 2);
			uint8_t *v = planar ? out + size / 4 : NULL;
			if (stride == 1 && !planar) {
				memcpy(out, row + start, uv_width);
			} else if (stride) {
				nv12_chroma(out, v, row + start * stride, uv_width, stride);
			} else if (planar) {
				for (int x = 0; x < width / 2; x++) {
					out[x] = row[chroma[x]];
					v[x] = row[chroma[x] + 1];
				}
			} else {
				for (int x = 0; x < width / 2; x++)
					memcpy(out + 2 * x, row + chroma[x], 2);
			}
		}
		start += width;
	}
}
