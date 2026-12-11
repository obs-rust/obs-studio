#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <setjmp.h>
#include <cmocka.h>

#include <linux/videodev2.h>

#include <libavcodec/avcodec.h>

#include <obs-module.h>

#include "v4l2-decoder.h"

/* obs-rust/obs-studio#6564: a webcam decoder must not use FFmpeg's frame
 * threading, which holds back one frame per thread (66-266 ms at 60 fps).
 * Slice threading plus AV_CODEC_FLAG_LOW_DELAY returns each frame as soon
 * as its packet is decoded. */

static void check_low_latency(int pixfmt)
{
	struct v4l2_decoder decoder;
	memset(&decoder, 0, sizeof(decoder));

	assert_int_equal(v4l2_init_decoder(&decoder, pixfmt), 0);
	assert_non_null(decoder.context);
	assert_int_equal(decoder.context->thread_type & FF_THREAD_FRAME, 0);
	assert_true(decoder.context->flags & AV_CODEC_FLAG_LOW_DELAY);
	v4l2_destroy_decoder(&decoder);
}

static void mjpeg_decoder_is_low_latency(void **state)
{
	(void)state;
	check_low_latency(V4L2_PIX_FMT_MJPEG);
}

static void h264_decoder_is_low_latency(void **state)
{
	(void)state;
	check_low_latency(V4L2_PIX_FMT_H264);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(mjpeg_decoder_is_low_latency),
		cmocka_unit_test(h264_decoder_is_low_latency),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
