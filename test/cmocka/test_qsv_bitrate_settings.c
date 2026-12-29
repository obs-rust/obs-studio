/* The QSV encoder gets the bitrates and the frame rate of the settings
 * (obs-rust/obs-studio#8301).
 *
 * obs-qsv11.c.h cut them to 16 bits, so 100000 kbps became 34464, and
 * 119.88 fps (120000/1001) became 54.41. test_qsv_high_bitrate.cpp has the way
 * from there to VPL.
 *
 * Compiles plugins/obs-qsv11/obs-qsv11.c.h with fake qsv_encoder_* functions
 * and a fake video: no Intel GPU needed. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include "plugins/obs-qsv11/build/obs-qsv11-c.pch.h"

static struct video_output_info test_video = {
	.format = VIDEO_FORMAT_NV12,
	.fps_num = 60,
	.fps_den = 1,
	.width = 1280,
	.height = 720,
	.colorspace = VIDEO_CS_709,
};

#define obs_encoder_video(encoder) ((void)(encoder), (video_t *)NULL)
#define video_output_get_info(video) ((void)(video), (const struct video_output_info *)&test_video)
#define obs_encoder_get_width(encoder) ((void)(encoder), test_video.width)
#define obs_encoder_get_height(encoder) ((void)(encoder), test_video.height)
#define obs_encoder_get_name(encoder) ((void)(encoder), "test")

#include "plugins/obs-qsv11/obs-qsv11.c.h"

struct adapter_info adapters[MAX_ADAPTERS];
size_t adapter_count;
size_t adapter_index;

const char *obs_module_text(const char *lookup_string)
{
	return lookup_string;
}

bool qsv_host_texture_valid(const struct encoder_texture *tex)
{
	return tex != NULL;
}

enum qsv_cpu_platform qsv_get_cpu_platform(void)
{
	return QSV_CPU_PLATFORM_INTEL;
}

static uint32_t live_target, live_max;

int qsv_encoder_reconfig(qsv_t *ctx, qsv_param_t *params)
{
	(void)ctx;
	live_target = params->nTargetBitRate;
	live_max = params->nMaxBitRate;
	return true;
}

int qsv_encoder_close(qsv_t *ctx)
{
	(void)ctx;
	return 0;
}

void qsv_encoder_version(unsigned short *major, unsigned short *minor)
{
	*major = 2;
	*minor = 9;
}

qsv_t *qsv_encoder_open(qsv_param_t *params, enum qsv_codec codec, bool useTexAlloc)
{
	(void)params;
	(void)codec;
	(void)useTexAlloc;
	return NULL;
}

void qsv_encoder_add_roi(qsv_t *ctx, const struct obs_encoder_roi *roi)
{
	(void)ctx;
	(void)roi;
}

void qsv_encoder_clear_roi(qsv_t *ctx)
{
	(void)ctx;
}

int qsv_encoder_encode(qsv_t *ctx, uint64_t ts, uint8_t *y, uint8_t *uv, uint32_t sy, uint32_t suv, mfxBitstream **bs)
{
	(void)ctx;
	(void)ts;
	(void)y;
	(void)uv;
	(void)sy;
	(void)suv;
	*bs = NULL;
	return -1;
}

int qsv_encoder_encode_tex(qsv_t *ctx, uint64_t ts, void *tex, uint64_t lock_key, uint64_t *next_key, mfxBitstream **bs)
{
	(void)ctx;
	(void)ts;
	(void)tex;
	*next_key = lock_key;
	*bs = NULL;
	return -1;
}

int qsv_encoder_headers(qsv_t *ctx, uint8_t **sps, uint8_t **pps, uint16_t *nsps, uint16_t *npps)
{
	(void)ctx;
	*sps = *pps = NULL;
	*nsps = *npps = 0;
	return 0;
}

int qsv_hevc_encoder_headers(qsv_t *ctx, uint8_t **vps, uint8_t **sps, uint8_t **pps, uint16_t *nvps, uint16_t *nsps,
			     uint16_t *npps)
{
	(void)ctx;
	*vps = *sps = *pps = NULL;
	*nvps = *nsps = *npps = 0;
	return 0;
}

static const uint32_t RATES[] = {50, 6000, 65535, 65536, 70000, 100000, 10000000};
#define NUM_RATES (sizeof(RATES) / sizeof(RATES[0]))

static obs_data_t *vbr_settings(uint32_t rate)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "rate_control", "VBR");
	obs_data_set_int(settings, "bitrate", rate);
	obs_data_set_int(settings, "max_bitrate", rate + 1);
	return settings;
}

static void new_encoder_gets_the_bitrate(void **state)
{
	(void)state;
	for (size_t i = 0; i < NUM_RATES; i++) {
		struct obs_qsv obsqsv = {0};
		obs_data_t *settings = vbr_settings(RATES[i]);
		update_params(&obsqsv, settings);
		obs_data_release(settings);
		assert_int_equal(obsqsv.params.nTargetBitRate, RATES[i]);
		assert_int_equal(obsqsv.params.nMaxBitRate, RATES[i] + 1);
	}
}

static void live_change_gets_the_bitrate(void **state)
{
	(void)state;
	for (size_t i = 0; i < NUM_RATES; i++) {
		struct obs_qsv obsqsv = {0};
		obs_data_t *settings = vbr_settings(RATES[i]);
		assert_true(obs_qsv_update(&obsqsv, settings));
		obs_data_release(settings);
		assert_int_equal(live_target, RATES[i]);
		assert_int_equal(live_max, RATES[i] + 1);
	}
}

static void new_encoder_gets_the_frame_rate(void **state)
{
	(void)state;
	static const uint32_t rates[][2] = {{60, 1}, {60000, 1001}, {120000, 1001}, {240, 1}};
	for (size_t i = 0; i < sizeof(rates) / sizeof(rates[0]); i++) {
		test_video.fps_num = rates[i][0];
		test_video.fps_den = rates[i][1];
		struct obs_qsv obsqsv = {0};
		obs_data_t *settings = vbr_settings(6000);
		update_params(&obsqsv, settings);
		obs_data_release(settings);
		assert_int_equal(obsqsv.params.nFpsNum, rates[i][0]);
		assert_int_equal(obsqsv.params.nFpsDen, rates[i][1]);
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(new_encoder_gets_the_bitrate),
		cmocka_unit_test(live_change_gets_the_bitrate),
		cmocka_unit_test(new_encoder_gets_the_frame_rate),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
