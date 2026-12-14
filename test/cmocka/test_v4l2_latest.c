#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
#include <util/platform.h>
#include "plugins/linux-v4l2/v4l2-input.c.h"

/* Run the actual capture loop synchronously. /dev/null stays selectable.
 * The camera always has another frame until the scripted burst runs out. */
static struct {
	os_event_t *stop;
	unsigned ready, dequeued, returned, outputs;
	unsigned fail_queue, bad_frame, last;
	bool held[4], streaming, fail_dequeue;
	uint32_t size[4];
	uint64_t started, elapsed, timestamp;
} camera;

#ifdef LIBV4L_HAVE_POSIX_IOCTL
int v4l2_ioctl(int fd, int request, ...)
#else
int v4l2_ioctl(int fd, unsigned long request, ...)
#endif
{
	(void)fd;
	if (request == VIDIOC_STREAMON || request == VIDIOC_STREAMOFF) {
		camera.streaming = request == VIDIOC_STREAMON;
		return 0;
	}
	va_list args;
	va_start(args, request);
	struct v4l2_buffer *buf = va_arg(args, struct v4l2_buffer *);
	va_end(args);
	if (request == VIDIOC_QBUF) {
		if (!camera.streaming)
			return 0;
		assert_true(buf->index < 4 && camera.held[buf->index]);
		camera.held[buf->index] = false;
		if (++camera.returned == camera.fail_queue) {
			errno = EIO;
			return -1;
		}
		return 0;
	}
	assert_int_equal(request, VIDIOC_DQBUF);
	if (camera.dequeued == camera.ready) {
		if (!camera.fail_dequeue)
			os_event_signal(camera.stop);
		errno = camera.fail_dequeue ? EIO : EAGAIN;
		return -1;
	}
	buf->index = camera.dequeued++ % 4;
	assert_false(camera.held[buf->index]);
	camera.held[buf->index] = true;
	buf->flags = camera.dequeued == camera.bad_frame ? V4L2_BUF_FLAG_ERROR : 0;
	buf->bytesused = camera.size[buf->index];
	buf->length = buf->bytesused;
	buf->sequence = camera.dequeued;
	buf->timestamp.tv_sec = 0;
	buf->timestamp.tv_usec = camera.dequeued * 33333;
	if (camera.dequeued == 1)
		camera.started = os_gettime_ns();
	return 0;
}

const char *obs_module_text(const char *lookup)
{
	return lookup;
}

void obs_source_output_video(obs_source_t *source, const struct obs_source_frame *frame)
{
	(void)source;
	camera.elapsed = os_gettime_ns() - camera.started;
	if (!camera.outputs++)
		assert_int_equal(frame->timestamp, 0);
	camera.last = frame->data[0][0];
	camera.timestamp = frame->timestamp;
	assert_int_equal(camera.dequeued, camera.returned + 1);
}

/* A real MJPEG packet so that the timing includes libavcodec. */
static AVPacket *picture(void)
{
	AVCodecContext *ctx = avcodec_alloc_context3(avcodec_find_encoder(AV_CODEC_ID_MJPEG));
	ctx->width = 640;
	ctx->height = 480;
	ctx->pix_fmt = AV_PIX_FMT_YUVJ420P;
	ctx->time_base = (AVRational){1, 30};
	assert_int_equal(avcodec_open2(ctx, ctx->codec, NULL), 0);
	AVFrame *frame = av_frame_alloc();
	frame->width = ctx->width;
	frame->height = ctx->height;
	frame->format = ctx->pix_fmt;
	assert_int_equal(av_frame_get_buffer(frame, 0), 0);
	for (int i = 0; i < 3; ++i)
		memset(frame->data[i], 128, (size_t)frame->linesize[i] * (i ? 240 : 480));
	AVPacket *packet = av_packet_alloc();
	assert_int_equal(avcodec_send_frame(ctx, frame), 0);
	assert_int_equal(avcodec_receive_packet(ctx, packet), 0);
	av_frame_free(&frame);
	avcodec_free_context(&ctx);
	return packet;
}

/* Split the 16x16 baseline sample from test_v4l2_corrupt_frame.c at the
 * IDR. Losing the parameter sets makes the picture undecodable. */
static uint8_t headers[33 + AV_INPUT_BUFFER_PADDING_SIZE] = {0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x0a, 0xdd, 0xec, 0x04, 0x40,
							     0, 0, 3, 0, 0x40, 0,    0,    0x0c, 0x83, 0xc4, 0x89, 0xe0,
							     0, 0, 0, 1, 0x68, 0xce, 0x0f, 0x2c, 0x80};
static uint8_t idr[14 + AV_INPUT_BUFFER_PADDING_SIZE] = {0,    0,    1,    0x65, 0x88, 0x84, 4,
							 0xbc, 0x98, 0xa0, 0,    0x20, 0x2f, 0x80};

static void capture(int format, bool buffering, unsigned ready, unsigned bad_frame, bool fail_dq, unsigned fail_q)
{
	memset(&camera, 0, sizeof(camera));
	camera.ready = ready;
	camera.bad_frame = bad_frame;
	camera.fail_dequeue = fail_dq;
	camera.fail_queue = fail_q;
	struct v4l2_mmap_info info[4];
	uint8_t pixels[4] = {1, 2, 3, 4};
	struct v4l2_data data = {.dev = open("/dev/null", O_RDONLY),
				 .device_id = "fixture",
				 .pixfmt = format,
				 .framerate = v4l2_pack_tuple(1, 30),
				 .timeout_frames = 5,
				 .buffers = {.count = 4, .info = info}};
	assert_true(data.dev >= 0);
	assert_int_equal(os_event_init(&data.event, OS_EVENT_TYPE_MANUAL), 0);
	camera.stop = data.event;
	obs_data_t *settings = obs_data_create();
	obs_data_set_bool(settings, "buffering", buffering);
	v4l2_update_source_flags(&data, settings);
	obs_data_release(settings);
	AVPacket *packet = NULL;
	if (format == V4L2_PIX_FMT_MJPEG)
		packet = picture();
	if (packet || format == V4L2_PIX_FMT_H264)
		assert_int_equal(v4l2_init_decoder(&data.decoder, format), 0);
	for (unsigned i = 0; i < 4; i++) {
		camera.size[i] = packet ? (uint32_t)packet->size : 1;
		info[i].start = packet ? packet->data : &pixels[i];
	}
	if (format == V4L2_PIX_FMT_H264) {
		info[0].start = headers;
		camera.size[0] = sizeof(headers) - AV_INPUT_BUFFER_PADDING_SIZE;
		info[1].start = idr;
		camera.size[1] = sizeof(idr) - AV_INPUT_BUFFER_PADDING_SIZE;
	}
	uint32_t attempt = 1;
	bool stopped = v4l2_capture(&data, &attempt);
	if (packet || format == V4L2_PIX_FMT_H264) {
		v4l2_destroy_decoder(&data.decoder);
		av_packet_free(&packet);
	}
	close(data.dev);
	os_event_destroy(data.event);
	assert_false(camera.streaming);
	assert_int_equal(stopped, !fail_dq && !fail_q);
	assert_int_equal(camera.dequeued, camera.returned);
}

static void latest_mjpeg(void **state)
{
	(void)state;
	capture(V4L2_PIX_FMT_MJPEG, false, 4, 0, false, 0);
	print_message("MJPEG burst: %u outputs, first DQ to last output %" PRIu64 " ns\n", camera.outputs,
		      camera.elapsed);
	assert_int_equal(camera.outputs, 1);
}

static void latest_raw(void **state)
{
	(void)state;
	capture(V4L2_PIX_FMT_YUYV, false, 3, 0, false, 0);
	assert_int_equal(camera.outputs, 1);
	assert_int_equal(camera.last, 3);
	capture(V4L2_PIX_FMT_YUYV, false, 3, 3, false, 0);
	assert_int_equal(camera.last, 2);
	assert_int_equal(camera.outputs, 1);
	capture(V4L2_PIX_FMT_YUYV, false, 5, 0, false, 0);
	assert_int_equal(camera.outputs, 2);
	assert_int_equal(camera.last, 1);
	assert_int_equal(camera.timestamp, 33333000);
}

static void fifo(void **state)
{
	(void)state;
	capture(V4L2_PIX_FMT_YUYV, true, 4, 0, false, 0);
	assert_int_equal(camera.outputs, 4);
	capture(V4L2_PIX_FMT_H264, false, 2, 0, false, 0);
	assert_int_equal(camera.outputs, 1);
}

static void drain_errors(void **state)
{
	(void)state;
	capture(V4L2_PIX_FMT_YUYV, false, 1, 0, true, 0);
	assert_int_equal(camera.outputs, 0);
	capture(V4L2_PIX_FMT_YUYV, false, 4, 0, false, 1);
	assert_int_equal(camera.dequeued, 2);
	assert_int_equal(camera.outputs, 0);
	capture(V4L2_PIX_FMT_YUYV, false, 4, 2, false, 1);
	assert_int_equal(camera.dequeued, 2);
	assert_int_equal(camera.outputs, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {cmocka_unit_test(latest_mjpeg), cmocka_unit_test(latest_raw),
					   cmocka_unit_test(fifo), cmocka_unit_test(drain_errors)};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
