/* obs-nvenc: the DTS lead must match the B-frames NVENC is really configured
 * with. Custom options can change frameIntervalP and gopLength after the
 * B-frames setting is read, and a lead that is too small puts DTS past PTS.
 *
 * The plugin's unity file is included here so the test can run the real
 * settings, custom option and encoder setup code. Only the driver calls and the
 * obs_encoder getters are replaced; no GPU is needed. */

#include "plugins/obs-nvenc/build/obs-nvenc.pch.h"

static const struct video_output_info test_video = {
	.format = VIDEO_FORMAT_NV12,
	.fps_num = 60,
	.fps_den = 1,
	.width = 1280,
	.height = 720,
	.colorspace = VIDEO_CS_709,
};

#define obs_encoder_video(encoder) ((void)(encoder), (video_t *)NULL)
#define video_output_get_info(video) ((void)(video), &test_video)
#define obs_encoder_get_width(encoder) ((void)(encoder), test_video.width)
#define obs_encoder_get_height(encoder) ((void)(encoder), test_video.height)
#define obs_encoder_get_preferred_video_format(encoder) ((void)(encoder), VIDEO_FORMAT_NONE)
#define obs_encoder_get_name(encoder) ((void)(encoder), "test")

#include "plugins/obs-nvenc/build/obs-nvenc.core+.h.c"

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

/* What the driver was given */
static uint32_t gop_length;
static int32_t frame_interval;

static NVENCSTATUS NVENCAPI fake_preset(void *session, GUID codec, GUID preset, NV_ENC_TUNING_INFO tuning,
					NV_ENC_PRESET_CONFIG *config)
{
	UNUSED_PARAMETER(session);
	UNUSED_PARAMETER(codec);
	UNUSED_PARAMETER(preset);
	UNUSED_PARAMETER(tuning);
	UNUSED_PARAMETER(config);
	return NV_ENC_SUCCESS;
}

static NVENCSTATUS NVENCAPI fake_initialize(void *session, NV_ENC_INITIALIZE_PARAMS *params)
{
	UNUSED_PARAMETER(session);
	gop_length = params->encodeConfig->gopLength;
	frame_interval = params->encodeConfig->frameIntervalP;
	return NV_ENC_SUCCESS;
}

/* Frames 0-2 are accepted, 3-5 dropped, then 6-8 accepted. */
static const int64_t pts[] = {0, 1, 2, 6, 7, 8};
#define FRAMES (sizeof(pts) / sizeof(pts[0]))

/* Configures an encoder, then checks the DTS of the packets that NVENC would
 * return for that configuration. first_dts is minus the number of B-frames. */
static void check(enum codec_type codec, int bf, const char *opts, int64_t first_dts)
{
	obs_data_t *settings = obs_data_create();
	if (codec == CODEC_H264)
		h264_nvenc_defaults(settings);
#ifdef ENABLE_HEVC
	else if (codec == CODEC_HEVC)
		hevc_nvenc_defaults(settings);
#endif
	else
		av1_nvenc_defaults(settings);
	obs_data_set_int(settings, "bf", bf);
	obs_data_set_string(settings, "opts", opts);

	struct nvenc_data enc = {.codec = codec, .non_texture = true};
	nvenc_properties_read(&enc.props, settings);
	nv.nvEncGetEncodePresetConfigEx = fake_preset;
	nv.nvEncInitializeEncoder = fake_initialize;
	assert_true(init_encoder(&enc, codec, settings, NULL));

	/* AV1 packets come out in display order; so do intra-only ones. */
	const size_t group = codec == CODEC_AV1 || gop_length == 1 || frame_interval < 1 ? 1 : (size_t)frame_interval;
	size_t order[FRAMES] = {0};
	for (size_t n = 1; n < FRAMES;) {
		const size_t first = n;
		const size_t p = first + group <= FRAMES ? first + group - 1 : FRAMES - 1;
		order[n++] = p;
		for (size_t b = first; b < p; b++)
			order[n++] = b;
	}

	for (size_t i = 0; i < FRAMES; i++)
		deque_push_back(&enc.dts_list, &pts[i], sizeof(pts[i]));
	int64_t last = 0;
	for (size_t i = 0; i < FRAMES; i++) {
		const int64_t dts = nvenc_next_dts(&enc.dts_list, &enc.dts_lead, 1);
		if (i)
			assert_true(dts > last);
		else
			assert_int_equal(dts, first_dts);
		assert_true(dts <= pts[order[i]]);
		last = dts;
	}

	deque_free(&enc.dts_list);
	obs_free_options(enc.props.opts);
	obs_data_release(enc.props.data);
	obs_data_release(settings);
}

static void check_reordering_codec(enum codec_type codec)
{
	check(codec, 0, "", 0);
	check(codec, 2, "", -2);
	/* The option raises, lowers or removes the B-frames of the setting. */
	check(codec, 0, "frameIntervalP=3", -2);
	check(codec, 1, "frameIntervalP=4", -3);
	check(codec, 4, "frameIntervalP=2", -1);
	check(codec, 2, "frameIntervalP=1", 0);
	/* All-intra */
	check(codec, 2, "frameIntervalP=0", 0);
	check(codec, 2, "keyint=1", 0);
	check(codec, 2, "gopLength=1", 0);
	check(codec, 0, "gopLength=1 frameIntervalP=3", 0);
}

static void h264_lead_follows_the_final_config(void **state)
{
	(void)state;
	check_reordering_codec(CODEC_H264);
}

#ifdef ENABLE_HEVC
static void hevc_lead_follows_the_final_config(void **state)
{
	(void)state;
	check_reordering_codec(CODEC_HEVC);
}
#endif

static void av1_has_no_lead(void **state)
{
	(void)state;
	check(CODEC_AV1, 0, "", 0);
	check(CODEC_AV1, 2, "", 0);
	check(CODEC_AV1, 0, "frameIntervalP=3", 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(h264_lead_follows_the_final_config),
#ifdef ENABLE_HEVC
		cmocka_unit_test(hevc_lead_follows_the_final_config),
#endif
		cmocka_unit_test(av1_has_no_lead),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
