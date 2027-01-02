/* A bitrate over 65535 kbps reaches the QSV encoder (obs-rust/obs-studio#8301).
 *
 * VPL has 16 bits for the bitrates and the buffer sizes, and a multiplier for
 * larger values. The plugin cut the bitrate to 16 bits instead: 100000 kbps
 * became 34464, and 70000 became 4464. The frame rate was cut in the same way,
 * so 119.88 fps (120000/1001) became 54.41.
 *
 * Compiles the plugin's real encoder (QSV_Encoder.cpp, QSV_Encoder_Internal.cpp)
 * against a fake of the libvpl C API that keeps what it is given: no Intel GPU
 * needed. test_qsv_bitrate_settings.c has the way from the settings. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
extern "C" {
#include <cmocka.h>
}

#include "plugins/obs-qsv11/build/obs-qsv11.core+.hpp.cpp"

/* ------------------------------------------------------------------------- */
/* Fake libvpl                                                               */

static mfxU16 fake_platform;
/* What the encoder was given at its start or at the last reset. */
static mfxVideoParam given;
static mfxU16 given_winbrc_max_avg;
static int resets;
static int fake_session_obj;

static void take_params(const mfxVideoParam *par)
{
	given = *par;
	given_winbrc_max_avg = 0;
	for (mfxU16 i = 0; i < par->NumExtParam; i++) {
		if (par->ExtParam[i]->BufferId == MFX_EXTBUFF_CODING_OPTION3) {
			given_winbrc_max_avg = ((mfxExtCodingOption3 *)par->ExtParam[i])->WinBRCMaxAvgKbps;
		}
	}
}

extern "C" {

mfxLoader MFXLoad(void)
{
	return (mfxLoader)&fake_session_obj;
}

void MFXUnload(mfxLoader loader)
{
	(void)loader;
}

mfxConfig MFXCreateConfig(mfxLoader loader)
{
	(void)loader;
	return (mfxConfig)&fake_session_obj;
}

mfxStatus MFXSetConfigFilterProperty(mfxConfig config, const mfxU8 *name, mfxVariant value)
{
	(void)config;
	(void)name;
	(void)value;
	return MFX_ERR_NONE;
}

mfxStatus MFXCreateSession(mfxLoader loader, mfxU32 i, mfxSession *session)
{
	(void)loader;
	(void)i;
	*session = (mfxSession)&fake_session_obj;
	return MFX_ERR_NONE;
}

mfxStatus MFXClose(mfxSession session)
{
	(void)session;
	return MFX_ERR_NONE;
}

mfxStatus MFXQueryVersion(mfxSession session, mfxVersion *version)
{
	(void)session;
	version->Major = 2;
	version->Minor = 13;
	return MFX_ERR_NONE;
}

mfxStatus MFXVideoCORE_QueryPlatform(mfxSession session, mfxPlatform *platform)
{
	(void)session;
	memset(platform, 0, sizeof(*platform));
	PRAGMA_WARN_PUSH
	PRAGMA_WARN_DEPRECATION
	platform->CodeName = fake_platform;
	PRAGMA_WARN_POP
	return MFX_ERR_NONE;
}

/* The fake's sync point is the task's bitstream: the "hardware" fills it in
 * when the frame completes. */
mfxStatus MFXVideoCORE_SyncOperation(mfxSession session, mfxSyncPoint syncp, mfxU32 wait)
{
	(void)session;
	(void)wait;
	mfxBitstream *bs = (mfxBitstream *)syncp;
	static const mfxU8 frame[] = {0, 0, 0, 1, 0x65, 0x88};
	memcpy(bs->Data, frame, sizeof(frame));
	bs->DataOffset = 0;
	bs->DataLength = sizeof(frame);
	bs->FrameType = MFX_FRAMETYPE_I | MFX_FRAMETYPE_IDR;
	return MFX_ERR_NONE;
}

mfxStatus MFXVideoENCODE_Query(mfxSession session, mfxVideoParam *in, mfxVideoParam *out)
{
	(void)session;
	(void)in;
	(void)out;
	return MFX_ERR_NONE;
}

mfxStatus MFXVideoENCODE_QueryIOSurf(mfxSession session, mfxVideoParam *par, mfxFrameAllocRequest *request)
{
	(void)session;
	request->Info = par->mfx.FrameInfo;
	request->NumFrameMin = 2;
	request->NumFrameSuggested = 2;
	return MFX_ERR_NONE;
}

mfxStatus MFXVideoENCODE_Init(mfxSession session, mfxVideoParam *par)
{
	(void)session;
	take_params(par);
	return MFX_ERR_NONE;
}

mfxStatus MFXVideoENCODE_Reset(mfxSession session, mfxVideoParam *par)
{
	(void)session;
	resets++;
	take_params(par);
	return MFX_ERR_NONE;
}

mfxStatus MFXVideoENCODE_Close(mfxSession session)
{
	(void)session;
	return MFX_ERR_NONE;
}

mfxStatus MFXVideoENCODE_GetVideoParam(mfxSession session, mfxVideoParam *par)
{
	(void)session;
	par->AsyncDepth = 2;
	par->mfx = given.mfx;
	return MFX_ERR_NONE;
}

mfxStatus MFXVideoENCODE_GetEncodeStat(mfxSession session, mfxEncodeStat *stat)
{
	(void)session;
	(void)stat;
	return MFX_ERR_UNSUPPORTED;
}

mfxStatus MFXVideoENCODE_EncodeFrameAsync(mfxSession session, mfxEncodeCtrl *ctrl, mfxFrameSurface1 *surface,
					  mfxBitstream *bs, mfxSyncPoint *syncp)
{
	(void)session;
	(void)ctrl;
	(void)surface;
	*syncp = (mfxSyncPoint)bs;
	return MFX_ERR_NONE;
}

mfxStatus MFXMemory_GetSurfaceForEncode(mfxSession session, mfxFrameSurface1 **surface)
{
	(void)session;
	(void)surface;
	return MFX_ERR_UNSUPPORTED;
}

void util_cpuid(int cpuinfo[4], int flags)
{
	(void)flags;
	memset(cpuinfo, 0, sizeof(int) * 4);
}

} /* extern "C" */

/* What the host part of the plugin (common_utils_<os>.cpp) provides. */

mfxStatus Initialize(mfxVersion version, mfxSession *pSession, mfxFrameAllocator *pmfxAllocator, mfxHDL *deviceHandle,
		     bool bCreateSharedHandles, enum qsv_codec codec, void **data)
{
	(void)version;
	(void)pmfxAllocator;
	(void)deviceHandle;
	(void)bCreateSharedHandles;
	(void)codec;
	*pSession = (mfxSession)&fake_session_obj;
	*data = NULL;
	return MFX_ERR_NONE;
}

void Release() {}

void ReleaseSessionData(void *data)
{
	(void)data;
}

mfxStatus simple_copytex(mfxHDL pthis, mfxMemId mid, void *tex, mfxU64 lock_key, mfxU64 *next_key)
{
	(void)pthis;
	(void)mid;
	(void)tex;
	*next_key = lock_key;
	return MFX_ERR_NONE;
}

void qsv_host_select_accel_mode(mfxConfig cfg, bool *use_d3d11, bool *use_tex_alloc)
{
	(void)cfg;
	*use_d3d11 = false;
	*use_tex_alloc = false;
}

void qsv_host_add_video_signal_info(mfxExtVideoSignalInfo *info, const qsv_param_t *pParams,
				    std::vector<mfxExtBuffer *> &extendedBuffers)
{
	(void)info;
	(void)pParams;
	(void)extendedBuffers;
}

/* ------------------------------------------------------------------------- */

#define WIDTH 64
#define HEIGHT 64

/* mfxPlatform code name (a deprecated enum field in libvpl). */
#define PLATFORM_BATTLEMAGE 52

static uint8_t plane_y[WIDTH * HEIGHT];
static uint8_t plane_uv[WIDTH * HEIGHT / 2];

static void default_params(qsv_param_t *params, mfxU16 rate_control, mfxU32 target, mfxU32 max)
{
	memset(params, 0, sizeof(*params));
	params->nTargetUsage = MFX_TARGETUSAGE_BALANCED;
	params->nWidth = WIDTH;
	params->nHeight = HEIGHT;
	params->nAsyncDepth = 2;
	params->nFpsNum = 60;
	params->nFpsDen = 1;
	params->nTargetBitRate = target;
	params->nMaxBitRate = max;
	params->nCodecProfile = MFX_PROFILE_AVC_HIGH;
	params->nRateControl = rate_control;
	params->nKeyIntSec = 2;
}

static qsv_t *open_encoder(qsv_param_t *params)
{
	qsv_t *ctx = qsv_encoder_open(params, QSV_CODEC_AVC, false);
	assert_non_null(ctx);
	return ctx;
}

/* What the encoder makes of a value it is given. */
static uint32_t real(mfxU16 value)
{
	return (uint32_t)value * (given.mfx.BRCParamMultiplier ? given.mfx.BRCParamMultiplier : 1);
}

/* As near as the multiplier allows: the encoder gets steps of it. */
static void check_near(const char *what, uint32_t value, uint32_t want)
{
	const uint32_t off = value > want ? value - want : want - value;
	const uint32_t allowed = given.mfx.BRCParamMultiplier / 2;
	if (off > allowed) {
		fprintf(stderr, "%s: %u, not %u\n", what, value, want);
	}
	assert_true(off <= allowed);
}

/* Any bitrate of the settings: 50 to 10000000 kbps. */
static const uint32_t RATES[] = {50,    6000,   60000,  65535,  65536,  65600,  70000,
				 80001, 100000, 131070, 131072, 150000, 500000, 10000000};

static void every_cbr_bitrate_arrives(void **state)
{
	(void)state;
	for (const uint32_t rate : RATES) {
		qsv_param_t params;
		default_params(&params, MFX_RATECONTROL_CBR, rate, 0);
		qsv_t *ctx = open_encoder(&params);
		check_near("CBR", real(given.mfx.TargetKbps), rate);
		qsv_encoder_close(ctx);
	}
}

static void every_vbr_bitrate_arrives(void **state)
{
	(void)state;
	for (const uint32_t rate : RATES) {
		qsv_param_t params;
		default_params(&params, MFX_RATECONTROL_VBR, 5000, rate);
		qsv_t *ctx = open_encoder(&params);
		check_near("VBR target", real(given.mfx.TargetKbps), 5000);
		check_near("VBR maximum", real(given.mfx.MaxKbps), rate);
		qsv_encoder_close(ctx);
	}
}

/* Up to 65535 kbps nothing changes: no multiplier, and the same buffer. */
static void small_bitrates_have_no_multiplier(void **state)
{
	(void)state;
	qsv_param_t params;
	default_params(&params, MFX_RATECONTROL_VBR, 40000, 65535);
	qsv_t *ctx = open_encoder(&params);
	assert_int_equal(given.mfx.BRCParamMultiplier, 0);
	assert_int_equal(given.mfx.TargetKbps, 40000);
	assert_int_equal(given.mfx.MaxKbps, 65535);
	assert_int_equal(given.mfx.BufferSizeInKB, 10000);
	assert_int_equal(given.mfx.InitialDelayInKB, 5000);
	qsv_encoder_close(ctx);
}

/* The buffer holds two seconds, up to what 16 bits hold, and the bitstream the
 * encoder writes to is as large. */
static void buffer_follows_the_bitrate(void **state)
{
	(void)state;
	const uint32_t want[][2] = {{100000, 25000}, {200000, 50000}, {10000000, 65535}};
	for (const auto &w : want) {
		qsv_param_t params;
		default_params(&params, MFX_RATECONTROL_CBR, w[0], 0);
		qsv_t *ctx = open_encoder(&params);
		check_near("buffer", real(given.mfx.BufferSizeInKB), w[1]);
		check_near("initial delay", real(given.mfx.InitialDelayInKB), w[1] / 2);

		mfxBitstream *bs = nullptr;
		for (uint64_t frame = 0; frame < 8 && !bs; frame++) {
			qsv_encoder_encode(ctx, frame, plane_y, plane_uv, WIDTH, WIDTH, &bs);
		}
		assert_non_null(bs);
		assert_int_equal(bs->MaxLength, real(given.mfx.BufferSizeInKB) * 1000);
		qsv_encoder_close(ctx);
	}
}

/* A live change over the limit and back: the buffer keeps its size. */
static void live_change_over_the_limit(void **state)
{
	(void)state;
	qsv_param_t params;
	default_params(&params, MFX_RATECONTROL_CBR, 20000, 0);
	qsv_t *ctx = open_encoder(&params);
	const uint32_t buffer = real(given.mfx.BufferSizeInKB);
	const uint32_t delay = real(given.mfx.InitialDelayInKB);
	resets = 0;

	int changes = 0;
	for (const uint32_t rate : {100000u, 34464u, 150000u, 20000u}) {
		params.nTargetBitRate = rate;
		assert_true(qsv_encoder_reconfig(ctx, &params));
		assert_int_equal(resets, ++changes);
		check_near("live target", real(given.mfx.TargetKbps), rate);
		check_near("buffer", real(given.mfx.BufferSizeInKB), buffer);
		check_near("initial delay", real(given.mfx.InitialDelayInKB), delay);
	}

	/* the same bitrate again is no change */
	params.nTargetBitRate = 20000;
	assert_true(qsv_encoder_reconfig(ctx, &params));
	assert_int_equal(resets, changes);
	qsv_encoder_close(ctx);
}

/* Optimized CBR (Battlemage and later): the maximum of the sliding window. */
static void sliding_window_follows(void **state)
{
	(void)state;
#if (MFX_VERSION_MAJOR >= 2 && MFX_VERSION_MINOR >= 13) || MFX_VERSION_MAJOR > 2
	qsv_param_t params;
	fake_platform = PLATFORM_BATTLEMAGE;
	default_params(&params, MFX_RATECONTROL_CBR, 100000, 0);
	qsv_t *ctx = open_encoder(&params);
	check_near("window", real(given_winbrc_max_avg), 130000);
	params.nTargetBitRate = 6000;
	assert_true(qsv_encoder_reconfig(ctx, &params));
	assert_int_equal(real(given_winbrc_max_avg), 7800);
	qsv_encoder_close(ctx);
	fake_platform = 0;
#else
	skip();
#endif
}

static void high_frame_rate_arrives(void **state)
{
	(void)state;
	qsv_param_t params;
	default_params(&params, MFX_RATECONTROL_CBR, 6000, 0);
	uint32_t num = 120000; /* not a constant that the compiler sees cut */
	params.nFpsNum = num;
	params.nFpsDen = 1001;
	qsv_t *ctx = open_encoder(&params);
	assert_int_equal(given.mfx.FrameInfo.FrameRateExtN, 120000);
	assert_int_equal(given.mfx.FrameInfo.FrameRateExtD, 1001);
	assert_int_equal(given.mfx.GopPicSize, 239); /* 2 s */
	qsv_encoder_close(ctx);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(every_cbr_bitrate_arrives),         cmocka_unit_test(every_vbr_bitrate_arrives),
		cmocka_unit_test(small_bitrates_have_no_multiplier), cmocka_unit_test(buffer_follows_the_bitrate),
		cmocka_unit_test(live_change_over_the_limit),        cmocka_unit_test(sliding_window_follows),
		cmocka_unit_test(high_frame_rate_arrives),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
