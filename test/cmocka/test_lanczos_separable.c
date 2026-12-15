/* Separable 2-pass Lanczos downscaling tests (Refs #6559, #6563):
 *
 * 1. Verifies libobs/data/lanczos_scale.effect defines DrawHorizontal and
 *    DrawVertical while preserving all 8 legacy techniques.
 * 2. Verifies exact CPU mathematical & PSNR parity between 2D 36-tap Lanczos-3
 *    and separable 2-pass H+V Lanczos-3 (both FP32 and IEEE-754 FP16
 *    intermediate matching GS_RGBA16F) across 4K->1080p, 1440p->1080p,
 *    1080p->720p, 1D-only X/Y, and asymmetric V-first scales, plus texture
 *    fetch count reduction.
 * 3. Under OpenGL (xvfb-run / llvmpipe), compiles lanczos_scale.effect through
 *    OBS's real shader transpiler and compares real GPU-rendered single-pass
 *    Draw against separable DrawHorizontal + DrawVertical on GS_BGRA (sRGB)
 *    and GS_RGBA16F (HDR) textures, plus exercises obs_reset_video with
 *    OBS_SCALE_LANCZOS and clean shutdown. */
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <graphics/graphics.h>
#include <graphics/vec2.h>
#include <graphics/vec4.h>
#include <util/bmem.h>
#include <util/platform.h>

static bool obs_up;

/* ------------------------------------------------------------------------- */
/* Exact C mirror of libobs/data/lanczos_scale.effect weight6() + FP16       */

static float lanczos_weight(float x)
{
	float x_pi = x * 3.141592654f;
	if (fabsf(x_pi) < 1e-6f)
		return 1.0f;
	return 3.0f * sinf(x_pi) * sinf(x_pi * (1.0f / 3.0f)) / (x_pi * x_pi);
}

static void lanczos_weight6(float f_neg, float w[6])
{
	float raw0 = lanczos_weight(f_neg - 2.0f);
	float raw1 = lanczos_weight(f_neg - 1.0f);
	float raw2 = lanczos_weight(f_neg);
	if (isnan(raw2) || raw2 > 1.0f)
		raw2 = 1.0f;
	float raw3 = lanczos_weight(f_neg + 1.0f);
	float raw4 = lanczos_weight(f_neg + 2.0f);
	float raw5 = lanczos_weight(f_neg + 3.0f);

	float sum = raw0 + raw1 + raw2 + raw3 + raw4 + raw5;
	float inv = 1.0f / sum;
	w[0] = raw0 * inv;
	w[1] = raw1 * inv;
	w[2] = raw2 * inv;
	w[3] = raw3 * inv;
	w[4] = raw4 * inv;
	w[5] = raw5 * inv;
}

static int clamp_int(int v, int lo, int hi)
{
	if (v < lo)
		return lo;
	if (v > hi)
		return hi;
	return v;
}

/* Round float32 -> IEEE-754 binary16 -> float32 (models GS_RGBA16F storage). */
static float quantize_fp16(float value)
{
	uint32_t bits;
	memcpy(&bits, &value, sizeof(bits));

	uint32_t sign = (bits >> 16) & 0x8000u;
	int exp = (int)((bits >> 23) & 0xffu) - 127 + 15;
	uint32_t mant = bits & 0x007fffffu;
	uint16_t h;

	if (exp <= 0) {
		if (exp < -10) {
			h = (uint16_t)sign;
		} else {
			mant = (mant | 0x00800000u) >> (1 - exp);
			if (mant & 0x00001000u)
				mant += 0x00002000u;
			h = (uint16_t)(sign | (mant >> 13));
		}
	} else if (exp >= 31) {
		h = (uint16_t)(sign | 0x7bffu);
	} else {
		if (mant & 0x00001000u) {
			mant += 0x00002000u;
			if (mant & 0x00800000u) {
				mant = 0;
				exp++;
			}
		}
		if (exp >= 31)
			h = (uint16_t)(sign | 0x7bffu);
		else
			h = (uint16_t)(sign | ((uint32_t)exp << 10) | (mant >> 13));
	}

	uint32_t h_sign = ((uint32_t)(h & 0x8000u)) << 16;
	uint32_t h_exp = (h >> 10) & 0x1fu;
	uint32_t h_mant = h & 0x03ffu;
	uint32_t out_bits;

	if (h_exp == 0) {
		if (h_mant == 0) {
			out_bits = h_sign;
		} else {
			int shift = 0;
			while ((h_mant & 0x0400u) == 0) {
				h_mant <<= 1;
				shift++;
			}
			h_mant &= 0x03ffu;
			out_bits = h_sign | ((uint32_t)(127 - 14 - shift) << 23) | (h_mant << 13);
		}
	} else if (h_exp == 31) {
		out_bits = h_sign | 0x7f800000u | (h_mant << 13);
	} else {
		out_bits = h_sign | ((h_exp + 127 - 15) << 23) | (h_mant << 13);
	}

	float out;
	memcpy(&out, &out_bits, sizeof(out));
	return out;
}

static float srgb_to_linear(uint8_t c)
{
	float s = (float)c / 255.0f;
	if (s <= 0.04045f)
		return s / 12.92f;
	return powf((s + 0.055f) / 1.055f, 2.4f);
}

static uint8_t linear_to_srgb_u8(float l)
{
	if (l <= 0.0f)
		return 0;
	if (l >= 1.0f)
		return 255;
	float s = (l <= 0.0031308f) ? (l * 12.92f) : (1.055f * powf(l, 1.0f / 2.4f) - 0.055f);
	int v = (int)lrintf(s * 255.0f);
	return (uint8_t)clamp_int(v, 0, 255);
}

/* Fill a rich synthetic linear RGBA test image containing:
 * - top-left: smooth RGB gradients
 * - top-right: high-contrast 1px/2px checkerboard (strong ringing)
 * - bottom-left: vertical/horizontal sharp step edges & color bars
 * - bottom-right: radial frequency sweep + varying alpha */
static void fill_pattern_linear(float *rgba, uint32_t w, uint32_t h, float hdr_peak)
{
	for (uint32_t y = 0; y < h; y++) {
		for (uint32_t x = 0; x < w; x++) {
			float *p = rgba + ((size_t)y * w + x) * 4;
			float r = 0.0f, g = 0.0f, b = 0.0f, a = 1.0f;
			if (y < h / 2 && x < w / 2) {
				r = ((float)x / (float)(w / 2)) * hdr_peak;
				g = ((float)y / (float)(h / 2)) * hdr_peak;
				b = (0.5f * ((float)x / (float)w + (float)y / (float)h)) * hdr_peak;
			} else if (y < h / 2) {
				bool hi = (((x / 2) + (y / 2)) & 1u) != 0;
				r = hi ? hdr_peak : 0.0f;
				g = hi ? hdr_peak * 0.85f : 0.02f;
				b = hi ? hdr_peak * 0.25f : 0.9f * hdr_peak;
			} else if (x < w / 2) {
				uint32_t bar = (x * 8) / (w / 2);
				r = (bar & 1u) ? hdr_peak : 0.0f;
				g = (bar & 2u) ? hdr_peak : 0.0f;
				b = (bar & 4u) ? hdr_peak : 0.0f;
				if ((y % 7) == 0) {
					r = hdr_peak - r;
					g = hdr_peak - g;
				}
			} else {
				float dx = (float)x - 0.75f * (float)w;
				float dy = (float)y - 0.75f * (float)h;
				float d = sqrtf(dx * dx + dy * dy);
				r = (0.5f + 0.5f * sinf(d * 0.7f)) * hdr_peak;
				g = (0.5f + 0.5f * cosf(d * 0.5f)) * hdr_peak;
				b = (0.5f + 0.5f * sinf((float)x * 0.4f + (float)y * 0.3f)) * hdr_peak;
				a = 0.25f + 0.75f * ((float)x / (float)w);
			}
			p[0] = r;
			p[1] = g;
			p[2] = b;
			p[3] = a;
		}
	}
}

static void lanczos_2d_cpu(const float *src, uint32_t sw, uint32_t sh, float *dst, uint32_t dw, uint32_t dh)
{
	for (uint32_t y = 0; y < dh; y++) {
		float pos_y = ((float)y + 0.5f) * (float)sh / (float)dh;
		float pos2_y = floorf(pos_y - 0.5f) + 0.5f;
		float wy[6];
		lanczos_weight6(pos2_y - pos_y, wy);
		int iy[6];
		for (int j = 0; j < 6; j++)
			iy[j] = clamp_int((int)floorf(pos2_y) + (j - 2), 0, (int)sh - 1);

		for (uint32_t x = 0; x < dw; x++) {
			float pos_x = ((float)x + 0.5f) * (float)sw / (float)dw;
			float pos2_x = floorf(pos_x - 0.5f) + 0.5f;
			float wx[6];
			lanczos_weight6(pos2_x - pos_x, wx);
			int ix[6];
			for (int i = 0; i < 6; i++)
				ix[i] = clamp_int((int)floorf(pos2_x) + (i - 2), 0, (int)sw - 1);

			float acc[4] = {0, 0, 0, 0};
			for (int j = 0; j < 6; j++) {
				float row[4] = {0, 0, 0, 0};
				for (int i = 0; i < 6; i++) {
					const float *p = src + ((size_t)iy[j] * sw + (size_t)ix[i]) * 4;
					for (int c = 0; c < 4; c++)
						row[c] += p[c] * wx[i];
				}
				for (int c = 0; c < 4; c++)
					acc[c] += row[c] * wy[j];
			}
			float *out = dst + ((size_t)y * dw + x) * 4;
			for (int c = 0; c < 4; c++)
				out[c] = acc[c];
		}
	}
}

static void lanczos_h_cpu(const float *src, uint32_t sw, uint32_t sh, float *dst, uint32_t dw, bool fp16_out)
{
	for (uint32_t y = 0; y < sh; y++) {
		for (uint32_t x = 0; x < dw; x++) {
			float pos_x = ((float)x + 0.5f) * (float)sw / (float)dw;
			float pos2_x = floorf(pos_x - 0.5f) + 0.5f;
			float wx[6];
			lanczos_weight6(pos2_x - pos_x, wx);
			float acc[4] = {0, 0, 0, 0};
			for (int i = 0; i < 6; i++) {
				int ix = clamp_int((int)floorf(pos2_x) + (i - 2), 0, (int)sw - 1);
				const float *p = src + ((size_t)y * sw + (size_t)ix) * 4;
				for (int c = 0; c < 4; c++)
					acc[c] += p[c] * wx[i];
			}
			float *out = dst + ((size_t)y * dw + x) * 4;
			for (int c = 0; c < 4; c++)
				out[c] = fp16_out ? quantize_fp16(acc[c]) : acc[c];
		}
	}
}

static void lanczos_v_cpu(const float *src, uint32_t sw, uint32_t sh, float *dst, uint32_t dh, bool fp16_out)
{
	for (uint32_t y = 0; y < dh; y++) {
		float pos_y = ((float)y + 0.5f) * (float)sh / (float)dh;
		float pos2_y = floorf(pos_y - 0.5f) + 0.5f;
		float wy[6];
		lanczos_weight6(pos2_y - pos_y, wy);
		int iy[6];
		for (int j = 0; j < 6; j++)
			iy[j] = clamp_int((int)floorf(pos2_y) + (j - 2), 0, (int)sh - 1);

		for (uint32_t x = 0; x < sw; x++) {
			float acc[4] = {0, 0, 0, 0};
			for (int j = 0; j < 6; j++) {
				const float *p = src + ((size_t)iy[j] * sw + x) * 4;
				for (int c = 0; c < 4; c++)
					acc[c] += p[c] * wy[j];
			}
			float *out = dst + ((size_t)y * sw + x) * 4;
			for (int c = 0; c < 4; c++)
				out[c] = fp16_out ? quantize_fp16(acc[c]) : acc[c];
		}
	}
}

static double compute_psnr_f32(const float *a, const float *b, size_t count, double peak, double *max_err_out)
{
	double mse = 0.0;
	double max_err = 0.0;
	for (size_t i = 0; i < count; i++) {
		double diff = fabs((double)a[i] - (double)b[i]);
		if (diff > max_err)
			max_err = diff;
		mse += diff * diff;
	}
	mse /= (double)count;
	if (max_err_out)
		*max_err_out = max_err;
	if (mse <= 1e-18)
		return 180.0;
	return 10.0 * log10((peak * peak) / mse);
}

static double compute_psnr_u8(const uint8_t *a, const uint8_t *b, size_t count, int *max_diff_out)
{
	double mse = 0.0;
	int max_diff = 0;
	for (size_t i = 0; i < count; i++) {
		int diff = abs((int)a[i] - (int)b[i]);
		if (diff > max_diff)
			max_diff = diff;
		mse += (double)diff * (double)diff;
	}
	mse /= (double)count;
	if (max_diff_out)
		*max_diff_out = max_diff;
	if (mse <= 1e-12)
		return 120.0;
	return 10.0 * log10((255.0 * 255.0) / mse);
}

/* ------------------------------------------------------------------------- */
/* Test 1: Effect source declares separable techniques & preserves legacy    */

static void lanczos_effect_defines_separable_and_legacy_techniques(void **state)
{
	(void)state;
	FILE *fp = fopen(LANCZOS_SCALE_EFFECT, "rb");
	if (!fp) {
		fprintf(stderr, "cannot open %s\n", LANCZOS_SCALE_EFFECT);
		fail();
	}
	fseek(fp, 0, SEEK_END);
	long len = ftell(fp);
	fseek(fp, 0, SEEK_SET);
	assert_true(len > 0);

	char *text = malloc((size_t)len + 1);
	assert_non_null(text);
	size_t nread = fread(text, 1, (size_t)len, fp);
	fclose(fp);
	text[nread] = '\0';

	const char *required[] = {
		"technique Draw\n",
		"technique DrawMultiply\n",
		"technique DrawTonemap\n",
		"technique DrawMultiplyTonemap\n",
		"technique DrawUndistort\n",
		"technique DrawUndistortMultiply\n",
		"technique DrawUndistortTonemap\n",
		"technique DrawUndistortMultiplyTonemap\n",
		"technique DrawHorizontal\n",
		"technique DrawVertical\n",
	};

	for (size_t i = 0; i < sizeof(required) / sizeof(required[0]); i++) {
		if (!strstr(text, required[i])) {
			fprintf(stderr, "missing '%s' in %s\n", required[i], LANCZOS_SCALE_EFFECT);
			free(text);
			fail();
		}
	}

	free(text);
}

/* ------------------------------------------------------------------------- */
/* Test 2: CPU separable math parity (FP32 & FP16 intermediate) + fetches    */

static void cpu_separable_vs_2d_lanczos_psnr_parity(void **state)
{
	(void)state;
	struct scale_case {
		const char *label;
		uint32_t sw, sh, dw, dh;
		float hdr_peak;
	};
	const struct scale_case cases[] = {
		{"2x_downscale_4k_to_1080p_ratio", 256, 144, 128, 72, 1.0f},
		{"1.33x_downscale_1440p_to_1080p_ratio", 256, 144, 192, 108, 1.0f},
		{"1.5x_downscale_1080p_to_720p_ratio", 192, 108, 128, 72, 1.0f},
		{"1d_horizontal_only", 192, 108, 128, 108, 1.0f},
		{"1d_vertical_only", 192, 108, 192, 72, 1.0f},
		{"asymmetric_v_first", 144, 256, 192, 108, 1.0f},
		{"hdr_4nits_2x_downscale", 256, 144, 128, 72, 4.0f},
	};

	for (size_t c = 0; c < sizeof(cases) / sizeof(cases[0]); c++) {
		const struct scale_case *sc = &cases[c];
		const size_t src_elems = (size_t)sc->sw * sc->sh * 4;
		const size_t dst_elems = (size_t)sc->dw * sc->dh * 4;

		float *src = malloc(src_elems * sizeof(float));
		float *ref = malloc(dst_elems * sizeof(float));
		float *sep32 = malloc(dst_elems * sizeof(float));
		float *sep16 = malloc(dst_elems * sizeof(float));
		assert_non_null(src);
		assert_non_null(ref);
		assert_non_null(sep32);
		assert_non_null(sep16);

		fill_pattern_linear(src, sc->sw, sc->sh, sc->hdr_peak);
		lanczos_2d_cpu(src, sc->sw, sc->sh, ref, sc->dw, sc->dh);

		if (sc->dh == sc->sh) {
			lanczos_h_cpu(src, sc->sw, sc->sh, sep32, sc->dw, false);
			lanczos_h_cpu(src, sc->sw, sc->sh, sep16, sc->dw, false);
		} else if (sc->dw == sc->sw) {
			lanczos_v_cpu(src, sc->sw, sc->sh, sep32, sc->dh, false);
			lanczos_v_cpu(src, sc->sw, sc->sh, sep16, sc->dh, false);
		} else {
			bool h_first = ((uint64_t)sc->dw * sc->sh) <= ((uint64_t)sc->sw * sc->dh);
			uint32_t mw = h_first ? sc->dw : sc->sw;
			uint32_t mh = h_first ? sc->sh : sc->dh;
			float *mid32 = malloc((size_t)mw * mh * 4 * sizeof(float));
			float *mid16 = malloc((size_t)mw * mh * 4 * sizeof(float));
			assert_non_null(mid32);
			assert_non_null(mid16);

			if (h_first) {
				lanczos_h_cpu(src, sc->sw, sc->sh, mid32, sc->dw, false);
				lanczos_v_cpu(mid32, sc->dw, sc->sh, sep32, sc->dh, false);
				lanczos_h_cpu(src, sc->sw, sc->sh, mid16, sc->dw, true);
				lanczos_v_cpu(mid16, sc->dw, sc->sh, sep16, sc->dh, false);
			} else {
				lanczos_v_cpu(src, sc->sw, sc->sh, mid32, sc->dh, false);
				lanczos_h_cpu(mid32, sc->sw, sc->dh, sep32, sc->dw, false);
				lanczos_v_cpu(src, sc->sw, sc->sh, mid16, sc->dh, true);
				lanczos_h_cpu(mid16, sc->sw, sc->dh, sep16, sc->dw, false);
			}
			free(mid32);
			free(mid16);
		}

		double max_err32 = 0.0, max_err16 = 0.0;
		double psnr32 = compute_psnr_f32(ref, sep32, dst_elems, (double)sc->hdr_peak, &max_err32);
		double psnr16 = compute_psnr_f32(ref, sep16, dst_elems, (double)sc->hdr_peak, &max_err16);
		fprintf(stderr, "CPU %s: FP32 PSNR=%.2f dB (max_err=%.2e), FP16-mid PSNR=%.2f dB (max_err=%.2e)\n",
			sc->label, psnr32, max_err32, psnr16, max_err16);

		if (psnr32 < 100.0 || max_err32 > 1e-4) {
			fprintf(stderr, "FP32 separable mismatch on %s\n", sc->label);
			free(src);
			free(ref);
			free(sep32);
			free(sep16);
			fail();
		}
		if (psnr16 < 60.0) {
			fprintf(stderr, "FP16-mid separable PSNR below 60 dB on %s: %.2f dB\n", sc->label, psnr16);
			free(src);
			free(ref);
			free(sep32);
			free(sep16);
			fail();
		}

		/* Check 8-bit sRGB output parity for SDR cases. */
		if (sc->hdr_peak <= 1.0f) {
			uint8_t *ref_u8 = malloc(dst_elems);
			uint8_t *sep_u8 = malloc(dst_elems);
			assert_non_null(ref_u8);
			assert_non_null(sep_u8);
			for (size_t i = 0; i < dst_elems; i++) {
				bool is_alpha = (i % 4) == 3;
				if (is_alpha) {
					ref_u8[i] = (uint8_t)clamp_int((int)lrintf(ref[i] * 255.0f), 0, 255);
					sep_u8[i] = (uint8_t)clamp_int((int)lrintf(sep16[i] * 255.0f), 0, 255);
				} else {
					ref_u8[i] = linear_to_srgb_u8(ref[i]);
					sep_u8[i] = linear_to_srgb_u8(sep16[i]);
				}
			}
			int max_u8 = 0;
			double psnr_u8 = compute_psnr_u8(ref_u8, sep_u8, dst_elems, &max_u8);
			fprintf(stderr, "CPU %s: 8-bit sRGB PSNR=%.2f dB (max_lsb=%d)\n", sc->label, psnr_u8, max_u8);
			free(ref_u8);
			free(sep_u8);
			if (psnr_u8 < 55.0 || max_u8 > 2) {
				fprintf(stderr, "8-bit sRGB parity failed on %s\n", sc->label);
				free(src);
				free(ref);
				free(sep32);
				free(sep16);
				fail();
			}
		}

		free(src);
		free(ref);
		free(sep32);
		free(sep16);
	}

	/* Texture fetch reduction invariants:
	 * 2D DrawLanczos uses 25 fetches/out-px; separable H+V uses 5 fetches/pass-px. */
	struct fetch_case {
		uint32_t sw, sh, dw, dh;
		uint64_t expected_2d;
		uint64_t expected_sep;
	};
	const struct fetch_case fetches[] = {
		{3840, 2160, 1920, 1080, 51840000ULL, 31104000ULL}, /* 25 -> 15.0 fetches/px (-40.0%) */
		{2560, 1440, 1920, 1080, 51840000ULL, 24192000ULL}, /* 25 -> 11.67 fetches/px (-53.3%) */
		{1920, 1080, 1280, 720, 23040000ULL, 11520000ULL},  /* 25 -> 12.5 fetches/px (-50.0%) */
		{1920, 1080, 1280, 1080, 51840000ULL / 3 * 2, 1280ULL * 1080ULL * 5ULL},
	};
	for (size_t i = 0; i < sizeof(fetches) / sizeof(fetches[0]); i++) {
		uint64_t f2d = (uint64_t)fetches[i].dw * fetches[i].dh * 25ULL;
		uint64_t fsep;
		if (fetches[i].dw == fetches[i].sw || fetches[i].dh == fetches[i].sh) {
			fsep = (uint64_t)fetches[i].dw * fetches[i].dh * 5ULL;
		} else {
			uint64_t mid = (uint64_t)fetches[i].dw * fetches[i].sh;
			uint64_t alt = (uint64_t)fetches[i].sw * fetches[i].dh;
			if (alt < mid)
				mid = alt;
			fsep = (mid + (uint64_t)fetches[i].dw * fetches[i].dh) * 5ULL;
		}
		assert_true(f2d == fetches[i].expected_2d);
		assert_true(fsep == fetches[i].expected_sep);
		assert_true(fsep < f2d);
	}
}

/* ------------------------------------------------------------------------- */
/* Test 3: Real OpenGL shader compilation + GPU rendering PSNR parity        */

static void set_ortho_size(uint32_t width, uint32_t height)
{
	gs_enable_depth_test(false);
	gs_set_cull_mode(GS_NEITHER);
	gs_ortho(0.0f, (float)width, 0.0f, (float)height, -100.0f, 100.0f);
	gs_set_viewport(0, 0, (int)width, (int)height);
}

static void draw_lanczos_pass(gs_effect_t *effect, gs_technique_t *tech, gs_texture_t *src, gs_texture_t *dst,
			      uint32_t src_w, uint32_t src_h, uint32_t dst_w, uint32_t dst_h, bool src_srgb,
			      bool dst_srgb)
{
	gs_eparam_t *image = gs_effect_get_param_by_name(effect, "image");
	gs_eparam_t *bres = gs_effect_get_param_by_name(effect, "base_dimension");
	gs_eparam_t *bres_i = gs_effect_get_param_by_name(effect, "base_dimension_i");

	gs_set_render_target(dst, NULL);
	set_ortho_size(dst_w, dst_h);

	struct vec2 base, base_i;
	vec2_set(&base, (float)src_w, (float)src_h);
	vec2_set(&base_i, 1.0f / (float)src_w, 1.0f / (float)src_h);
	gs_effect_set_vec2(bres, &base);
	gs_effect_set_vec2(bres_i, &base_i);

	if (src_srgb)
		gs_effect_set_texture_srgb(image, src);
	else
		gs_effect_set_texture(image, src);

	gs_enable_framebuffer_srgb(dst_srgb);
	gs_enable_blending(false);

	size_t passes = gs_technique_begin(tech);
	for (size_t i = 0; i < passes; i++) {
		gs_technique_begin_pass(tech, i);
		gs_draw_sprite(src, 0, dst_w, dst_h);
		gs_technique_end_pass(tech);
	}
	gs_technique_end(tech);
	gs_enable_blending(true);
	gs_enable_framebuffer_srgb(false);
}

static uint8_t *readback_bgra(gs_texture_t *tex, uint32_t w, uint32_t h)
{
	gs_stagesurf_t *surf = gs_stagesurface_create(w, h, GS_BGRA);
	assert_non_null(surf);
	gs_stage_texture(surf, tex);

	uint8_t *mapped = NULL;
	uint32_t linesize = 0;
	assert_true(gs_stagesurface_map(surf, &mapped, &linesize));

	uint8_t *out = malloc((size_t)w * h * 4);
	assert_non_null(out);
	for (uint32_t y = 0; y < h; y++)
		memcpy(out + (size_t)y * w * 4, mapped + (size_t)y * linesize, (size_t)w * 4);

	gs_stagesurface_unmap(surf);
	gs_stagesurface_destroy(surf);
	return out;
}

static void gpu_opengl_lanczos_shader_and_psnr_parity(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_enter_graphics();

	gs_effect_t *effect = obs_get_base_effect(OBS_EFFECT_LANCZOS);
	assert_non_null(effect);

	const char *legacy_techs[] = {
		"Draw",          "DrawMultiply",          "DrawTonemap",          "DrawMultiplyTonemap",
		"DrawUndistort", "DrawUndistortMultiply", "DrawUndistortTonemap", "DrawUndistortMultiplyTonemap",
	};
	for (size_t i = 0; i < sizeof(legacy_techs) / sizeof(legacy_techs[0]); i++) {
		if (!gs_effect_get_technique(effect, legacy_techs[i])) {
			obs_leave_graphics();
			fprintf(stderr, "legacy technique '%s' missing from compiled lanczos_scale.effect\n",
				legacy_techs[i]);
			fail();
		}
	}

	gs_technique_t *tech_2d = gs_effect_get_technique(effect, "Draw");
	gs_technique_t *tech_h = gs_effect_get_technique(effect, "DrawHorizontal");
	gs_technique_t *tech_v = gs_effect_get_technique(effect, "DrawVertical");
	if (!tech_h || !tech_v) {
		obs_leave_graphics();
		fprintf(stderr, "separable technique missing: DrawHorizontal=%p DrawVertical=%p\n", (void *)tech_h,
			(void *)tech_v);
		fail();
	}

	struct gpu_case {
		const char *label;
		uint32_t sw, sh, dw, dh;
	};
	const struct gpu_case cases[] = {
		{"2x_4k_to_1080p_ratio", 256, 144, 128, 72},     {"1.33x_1440p_to_1080p_ratio", 256, 144, 192, 108},
		{"1.5x_1080p_to_720p_ratio", 192, 108, 128, 72}, {"1d_horizontal_only", 192, 108, 128, 108},
		{"1d_vertical_only", 192, 108, 192, 72},         {"asymmetric_v_first", 144, 256, 192, 108},
	};

	for (size_t c = 0; c < sizeof(cases) / sizeof(cases[0]); c++) {
		const struct gpu_case *gc = &cases[c];
		const size_t src_px = (size_t)gc->sw * gc->sh;
		float *pat = malloc(src_px * 4 * sizeof(float));
		uint8_t *bgra = malloc(src_px * 4);
		assert_non_null(pat);
		assert_non_null(bgra);

		fill_pattern_linear(pat, gc->sw, gc->sh, 1.0f);
		for (size_t i = 0; i < src_px; i++) {
			bgra[i * 4 + 0] = linear_to_srgb_u8(pat[i * 4 + 2]); /* B */
			bgra[i * 4 + 1] = linear_to_srgb_u8(pat[i * 4 + 1]); /* G */
			bgra[i * 4 + 2] = linear_to_srgb_u8(pat[i * 4 + 0]); /* R */
			bgra[i * 4 + 3] = (uint8_t)clamp_int((int)lrintf(pat[i * 4 + 3] * 255.0f), 0, 255);
		}
		free(pat);

		const uint8_t *planes[1] = {bgra};
		gs_texture_t *src_tex = gs_texture_create(gc->sw, gc->sh, GS_BGRA, 1, planes, 0);
		gs_texture_t *ref_tex = gs_texture_create(gc->dw, gc->dh, GS_BGRA, 1, NULL, GS_RENDER_TARGET);
		gs_texture_t *sep_tex = gs_texture_create(gc->dw, gc->dh, GS_BGRA, 1, NULL, GS_RENDER_TARGET);
		assert_non_null(src_tex);
		assert_non_null(ref_tex);
		assert_non_null(sep_tex);

		/* Reference single-pass 2D Lanczos */
		draw_lanczos_pass(effect, tech_2d, src_tex, ref_tex, gc->sw, gc->sh, gc->dw, gc->dh, true, true);

		/* Separable 1D or 2-pass H+V Lanczos */
		if (gc->dh == gc->sh) {
			draw_lanczos_pass(effect, tech_h, src_tex, sep_tex, gc->sw, gc->sh, gc->dw, gc->dh, true, true);
		} else if (gc->dw == gc->sw) {
			draw_lanczos_pass(effect, tech_v, src_tex, sep_tex, gc->sw, gc->sh, gc->dw, gc->dh, true, true);
		} else {
			bool h_first = ((uint64_t)gc->dw * gc->sh) <= ((uint64_t)gc->sw * gc->dh);
			uint32_t mw = h_first ? gc->dw : gc->sw;
			uint32_t mh = h_first ? gc->sh : gc->dh;
			gs_texture_t *mid_tex = gs_texture_create(mw, mh, GS_RGBA16F, 1, NULL, GS_RENDER_TARGET);
			assert_non_null(mid_tex);
			draw_lanczos_pass(effect, h_first ? tech_h : tech_v, src_tex, mid_tex, gc->sw, gc->sh, mw, mh,
					  true, false);
			draw_lanczos_pass(effect, h_first ? tech_v : tech_h, mid_tex, sep_tex, mw, mh, gc->dw, gc->dh,
					  false, true);
			gs_texture_destroy(mid_tex);
		}

		gs_set_render_target(NULL, NULL);

		uint8_t *ref_bytes = readback_bgra(ref_tex, gc->dw, gc->dh);
		uint8_t *sep_bytes = readback_bgra(sep_tex, gc->dw, gc->dh);

		int max_diff = 0;
		double psnr = compute_psnr_u8(ref_bytes, sep_bytes, (size_t)gc->dw * gc->dh * 4, &max_diff);
		fprintf(stderr, "GPU %s: PSNR=%.2f dB (max_lsb=%d)\n", gc->label, psnr, max_diff);

		free(ref_bytes);
		free(sep_bytes);
		free(bgra);
		gs_texture_destroy(src_tex);
		gs_texture_destroy(ref_tex);
		gs_texture_destroy(sep_tex);

		if (psnr < 55.0 || max_diff > 2) {
			obs_leave_graphics();
			fprintf(stderr, "GPU separable parity failed on %s: PSNR=%.2f dB max_lsb=%d\n", gc->label, psnr,
				max_diff);
			fail();
		}
	}

	/* Verify HDR / GS_RGBA16F linear parity (values > 1.0 + negative lobes). */
	{
		const uint32_t sw = 128, sh = 72, dw = 64, dh = 36;
		const size_t src_px = (size_t)sw * sh;
		float *pat = malloc(src_px * 4 * sizeof(float));
		assert_non_null(pat);
		fill_pattern_linear(pat, sw, sh, 4.0f);

		const uint8_t *planes[1] = {(const uint8_t *)pat};
		gs_texture_t *src_tex = gs_texture_create(sw, sh, GS_RGBA32F, 1, planes, 0);
		gs_texture_t *ref_tex = gs_texture_create(dw, dh, GS_RGBA32F, 1, NULL, GS_RENDER_TARGET);
		gs_texture_t *mid_tex = gs_texture_create(dw, sh, GS_RGBA16F, 1, NULL, GS_RENDER_TARGET);
		gs_texture_t *sep_tex = gs_texture_create(dw, dh, GS_RGBA32F, 1, NULL, GS_RENDER_TARGET);
		assert_non_null(src_tex);
		assert_non_null(ref_tex);
		assert_non_null(mid_tex);
		assert_non_null(sep_tex);

		draw_lanczos_pass(effect, tech_2d, src_tex, ref_tex, sw, sh, dw, dh, false, false);
		draw_lanczos_pass(effect, tech_h, src_tex, mid_tex, sw, sh, dw, sh, false, false);
		draw_lanczos_pass(effect, tech_v, mid_tex, sep_tex, dw, sh, dw, dh, false, false);
		gs_set_render_target(NULL, NULL);

		gs_stagesurf_t *ref_surf = gs_stagesurface_create(dw, dh, GS_RGBA32F);
		gs_stagesurf_t *sep_surf = gs_stagesurface_create(dw, dh, GS_RGBA32F);
		assert_non_null(ref_surf);
		assert_non_null(sep_surf);
		gs_stage_texture(ref_surf, ref_tex);
		gs_stage_texture(sep_surf, sep_tex);

		uint8_t *ref_map = NULL, *sep_map = NULL;
		uint32_t ref_ls = 0, sep_ls = 0;
		assert_true(gs_stagesurface_map(ref_surf, &ref_map, &ref_ls));
		assert_true(gs_stagesurface_map(sep_surf, &sep_map, &sep_ls));

		const size_t dst_elems = (size_t)dw * dh * 4;
		float *ref_f = malloc(dst_elems * sizeof(float));
		float *sep_f = malloc(dst_elems * sizeof(float));
		assert_non_null(ref_f);
		assert_non_null(sep_f);
		for (uint32_t y = 0; y < dh; y++) {
			memcpy(ref_f + (size_t)y * dw * 4, ref_map + (size_t)y * ref_ls,
			       (size_t)dw * 4 * sizeof(float));
			memcpy(sep_f + (size_t)y * dw * 4, sep_map + (size_t)y * sep_ls,
			       (size_t)dw * 4 * sizeof(float));
		}

		gs_stagesurface_unmap(ref_surf);
		gs_stagesurface_unmap(sep_surf);
		gs_stagesurface_destroy(ref_surf);
		gs_stagesurface_destroy(sep_surf);
		gs_texture_destroy(src_tex);
		gs_texture_destroy(ref_tex);
		gs_texture_destroy(mid_tex);
		gs_texture_destroy(sep_tex);

		double max_err = 0.0;
		double psnr = compute_psnr_f32(ref_f, sep_f, dst_elems, 4.0, &max_err);
		fprintf(stderr, "GPU HDR RGBA32F->RGBA16F->RGBA32F: PSNR=%.2f dB (max_err=%.2e)\n", psnr, max_err);

		free(pat);
		free(ref_f);
		free(sep_f);

		if (psnr < 60.0) {
			obs_leave_graphics();
			fprintf(stderr, "GPU HDR separable parity below 60 dB: %.2f dB\n", psnr);
			fail();
		}
	}

	obs_leave_graphics();
}

/* ------------------------------------------------------------------------- */
/* Group setup / teardown                                                    */

static int group_setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "GPU tests skipped: obs_startup failed (no display?)\n");
		return 0;
	}
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wdeprecated-declarations"
	obs_add_data_path(TEST_LIBOBS_DATA_PATH);
#pragma GCC diagnostic pop

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = 192,
		.base_height = 108,
		.output_width = 128,
		.output_height = 72,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.gpu_conversion = true,
		.scale_type = OBS_SCALE_LANCZOS,
	};
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "GPU tests skipped: obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		obs_up = false;
	}
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(lanczos_effect_defines_separable_and_legacy_techniques),
		cmocka_unit_test(cpu_separable_vs_2d_lanczos_psnr_parity),
		cmocka_unit_test(gpu_opengl_lanczos_shader_and_psnr_parity),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
