/* Two mistakes in the encoders of obs-ffmpeg (obs-rust/obs-studio#8164), shown
 * without a GPU:
 *
 * - A VA-API encoder with a rate control that it does not know, from an edited
 *   or foreign profile, crashed: get_rc_mode() returned the end marker of its
 *   table, which has no name. It is CBR now.
 * - The AV1 VA-API encoders and OpenH264 had no request_keyframe, so a
 *   recording that joins a running encoder waited for the next scheduled
 *   keyframe (obsproject/obs-studio#12069). test_encoder_join_keyframe.c
 *   measures that wait with the encoders that a machine has.
 *
 * The real sources are compiled in. Only avcodec_send_frame() is replaced: it
 * keeps the picture type that the encoder library would get. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#define avcodec_send_frame fake_avcodec_send_frame

#include "plugins/obs-ffmpeg/obs-ffmpeg-vaapi.c.h"
#include "plugins/obs-ffmpeg/obs-ffmpeg-video-encoders.c.h"
#include "plugins/obs-ffmpeg/obs-ffmpeg-openh264.c.h"

const char *obs_module_text(const char *lookup)
{
	return lookup;
}

static enum AVPictureType sent_type;

int fake_avcodec_send_frame(AVCodecContext *context, const AVFrame *frame)
{
	(void)context;
	sent_type = frame->pict_type;
	return AVERROR_EOF; /* no packet, and no error for the caller */
}

/* ------------------------------------------------------------------------- */
/* rate control */

static void known_rate_controls(void **state)
{
	(void)state;
	assert_string_equal(get_rc_mode("CBR")->name, "CBR");
	assert_string_equal(get_rc_mode("CQP")->name, "CQP");
	assert_string_equal(get_rc_mode("VBR")->name, "VBR");
	assert_string_equal(get_rc_mode("qvbr")->name, "QVBR");
}

static void check_is_cbr(const char *name)
{
	const rc_mode_t *mode = get_rc_mode(name);
	assert_non_null(mode->name); /* vaapi_update() compares it */
	assert_string_equal(mode->name, "CBR");
	assert_true(mode->bitrate);
}

static void unknown_rate_control_is_cbr(void **state)
{
	(void)state;
	check_is_cbr("ICQ");
}

static void empty_rate_control_is_cbr(void **state)
{
	(void)state;
	check_is_cbr("");
}

/* The settings window showed no bitrate field for such a profile. */
static void unknown_rate_control_shows_the_bitrate(void **state)
{
	(void)state;
	obs_properties_t *props = obs_properties_create();
	obs_property_t *qp = obs_properties_add_int(props, "qp", "qp", 0, 51, 1);
	obs_property_t *bitrate = obs_properties_add_int(props, "bitrate", "bitrate", 0, 300000, 50);
	obs_property_t *maxrate = obs_properties_add_int(props, "maxrate", "maxrate", 0, 300000, 50);
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "rate_control", "ICQ");

	assert_true(vaapi_rate_control_modified(props, NULL, settings));
	const bool bitrate_visible = obs_property_visible(bitrate);
	const bool others_visible = obs_property_visible(qp) || obs_property_visible(maxrate);
	obs_data_release(settings);
	obs_properties_destroy(props);

	assert_true(bitrate_visible);
	assert_false(others_visible);
}

/* ------------------------------------------------------------------------- */
/* keyframe requests */

/* One request makes the next frame an I frame, and only that one. */
static void check_vaapi(const struct obs_encoder_info *info)
{
	assert_non_null(info->request_keyframe);
	struct vaapi_encoder enc = {0};
	AVFrame *frame = av_frame_alloc();
	enc.packet = av_packet_alloc();
	struct encoder_packet packet = {0};
	bool received = false;

	enum AVPictureType types[3];
	for (int i = 0; i < 3; i++) {
		if (i == 1)
			info->request_keyframe(&enc);
		assert_true(vaapi_encode_internal(&enc, frame, &packet, &received));
		types[i] = sent_type;
	}
	av_frame_free(&frame);
	av_packet_free(&enc.packet);

	assert_int_equal(types[0], AV_PICTURE_TYPE_NONE);
	assert_int_equal(types[1], AV_PICTURE_TYPE_I);
	assert_int_equal(types[2], AV_PICTURE_TYPE_NONE);
}

static void vaapi_h264_makes_a_keyframe(void **state)
{
	(void)state;
	check_vaapi(&h264_vaapi_encoder_info);
	check_vaapi(&h264_vaapi_encoder_tex_info);
}

static void vaapi_av1_makes_a_keyframe(void **state)
{
	(void)state;
	check_vaapi(&av1_vaapi_encoder_info);
}

static void vaapi_av1_texture_makes_a_keyframe(void **state)
{
	(void)state;
	check_vaapi(&av1_vaapi_encoder_tex_info);
}

static void openh264_makes_a_keyframe(void **state)
{
	(void)state;
	assert_non_null(openh264_encoder_info.request_keyframe);
	struct openh264_encoder enc = {0};
	AVCodecContext *context = avcodec_alloc_context3(NULL);
	context->pix_fmt = AV_PIX_FMT_YUV420P;
	enc.ffve.context = context;
	enc.ffve.vframe = av_frame_alloc();
	struct encoder_frame frame = {0}; /* no lines to copy: the height is 0 */
	struct encoder_packet packet = {0};
	bool received = false;

	enum AVPictureType types[3];
	for (int i = 0; i < 3; i++) {
		if (i == 1)
			openh264_encoder_info.request_keyframe(&enc);
		assert_true(openh264_encoder_info.encode(&enc, &frame, &packet, &received));
		types[i] = sent_type;
	}
	av_frame_free(&enc.ffve.vframe);
	avcodec_free_context(&context);

	assert_int_equal(types[0], AV_PICTURE_TYPE_NONE);
	assert_int_equal(types[1], AV_PICTURE_TYPE_I);
	assert_int_equal(types[2], AV_PICTURE_TYPE_NONE);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(known_rate_controls),
		cmocka_unit_test(unknown_rate_control_is_cbr),
		cmocka_unit_test(empty_rate_control_is_cbr),
		cmocka_unit_test(unknown_rate_control_shows_the_bitrate),
		cmocka_unit_test(vaapi_h264_makes_a_keyframe),
		cmocka_unit_test(vaapi_av1_makes_a_keyframe),
		cmocka_unit_test(vaapi_av1_texture_makes_a_keyframe),
		cmocka_unit_test(openh264_makes_a_keyframe),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
