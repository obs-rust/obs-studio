/* linux-v4l2: the virtual camera writes NV12 when the device takes it
 * (#6565). It always asked v4l2loopback for YUYV, so libobs ran a full-frame
 * CPU swscale from the NV12 canvas to YUY2 for every frame, and each frame
 * was a third larger than the NV12 image it came from.
 *
 * vcam_format_negotiate() accepts an NV12 device with a frame of
 * width * height * 3 / 2 bytes, keeps YUYV for devices that only take that,
 * and refuses NV12 at odd sizes it cannot subsample. virtual_video() writes
 * one contiguous NV12 image to the device even when OBS hands over planes
 * that are padded or apart in memory. Kept separate from the other vcam
 * tests so existing C tests stay untouched. */

#define _GNU_SOURCE

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include "plugins/linux-v4l2/v4l2-output.c.h"

static struct v4l2_pix_format pix_of(uint32_t fourcc, uint32_t width, uint32_t height)
{
	struct v4l2_pix_format pix = {0};
	pix.width = width;
	pix.height = height;
	pix.pixelformat = fourcc;
	return pix;
}

static void nv12_device_gets_nv12_frames(void **state)
{
	(void)state;
	struct v4l2_pix_format pix = pix_of(V4L2_PIX_FMT_NV12, 1280, 720);
	struct vcam_format f = {0};

	assert_true(vcam_format_negotiate(1280, 720, &pix, &f));
	assert_int_equal(f.pixelformat, V4L2_PIX_FMT_NV12);
	assert_int_equal(f.width, 1280);
	assert_int_equal(f.height, 720);
	assert_int_equal(f.frame_size, 1280 * 720 * 3 / 2);
}

static void yuyv_device_still_gets_yuyv_frames(void **state)
{
	(void)state;
	struct v4l2_pix_format pix = pix_of(V4L2_PIX_FMT_YUYV, 640, 480);
	struct vcam_format f = {0};

	assert_true(vcam_format_negotiate(1280, 720, &pix, &f));
	assert_int_equal(f.pixelformat, V4L2_PIX_FMT_YUYV);
	assert_int_equal(f.frame_size, 640 * 480 * 2);
}

static void nv12_at_odd_size_is_refused(void **state)
{
	(void)state;
	struct v4l2_pix_format pix = pix_of(V4L2_PIX_FMT_NV12, 641, 481);
	struct vcam_format f = {0};

	assert_false(vcam_format_negotiate(641, 481, &pix, &f));
}

#define W 8u
#define H 4u
#define PAD 8u

/* OBS hands over a Y plane and a UV plane with padded rows and a gap
 * between them; the device must get W*H luma bytes then W*H/2 chroma bytes. */
static void nv12_planes_are_packed_for_the_device(void **state)
{
	(void)state;
	static uint8_t y[(W + PAD) * H];
	static uint8_t gap[64];
	static uint8_t uv[(W + PAD) * (H / 2)];
	uint8_t expected[W * H * 3 / 2];
	uint8_t got[sizeof(expected) * 2];
	(void)gap;

	memset(y, 0xEE, sizeof(y));
	memset(uv, 0xEE, sizeof(uv));
	size_t n = 0;
	for (uint32_t r = 0; r < H; r++)
		for (uint32_t c = 0; c < W; c++)
			expected[n++] = y[r * (W + PAD) + c] = (uint8_t)(r * W + c);
	for (uint32_t r = 0; r < H / 2; r++)
		for (uint32_t c = 0; c < W; c++)
			expected[n++] = uv[r * (W + PAD) + c] = (uint8_t)(0x80 + r * W + c);

	int dev[2];
	assert_int_equal(pipe2(dev, O_NONBLOCK | O_CLOEXEC), 0);
	obs_data_t *settings = obs_data_create();
	struct virtualcam_data *vcam = virtualcam_create(settings, NULL);
	obs_data_release(settings);
	vcam->device = dev[1];
	vcam->nv12 = true;
	vcam->width = W;
	vcam->height = H;
	vcam->frame_size = W * H * 3 / 2;

	struct video_data frame = {0};
	frame.data[0] = y;
	frame.data[1] = uv;
	frame.linesize[0] = W + PAD;
	frame.linesize[1] = W + PAD;
	frame.timestamp = 1;
	virtualcam_info.raw_video(vcam, &frame);

	ssize_t r = read(dev[0], got, sizeof(got));
	assert_int_equal(r, (ssize_t)sizeof(expected));
	assert_memory_equal(got, expected, sizeof(expected));

	vcam->device = -1;
	virtualcam_destroy(vcam);
	close(dev[0]);
	close(dev[1]);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(nv12_device_gets_nv12_frames),
		cmocka_unit_test(yuyv_device_still_gets_yuyv_frames),
		cmocka_unit_test(nv12_at_odd_size_is_refused),
		cmocka_unit_test(nv12_planes_are_packed_for_the_device),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
