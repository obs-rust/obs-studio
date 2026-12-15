/* linux-v4l2: the Virtual Camera must not run blocking write() calls on the
 * OBS video callback thread (virtual_video) or audio callback thread
 * (virtual_audio -> vcam_sync_flush) (#6565).
 *
 * The real v4l2-output.c.h is compiled in with ioctl() and write() wrapped
 * (--wrap) so try_connect() negotiates a fake device without needing a live
 * v4l2loopback kernel module or display, and the test can deterministically
 * hold write() on a condition-variable gate to verify:
 *   1. A stalled write() does not block virtual_video().
 *   2. A stalled write() does not block virtual_audio() / vcam_sync_flush().
 *   3. Burst frames submitted while write() is stalled overwrite the pending
 *      slot in place (latest-frame semantics, O(1) memory) and deliver exact
 *      packed NV12 bytes for the newest frame.
 *   4. Short writes, EINTR, and EIO write errors are handled without losing
 *      bytes or wedging the writer thread.
 *   5. virtualcam_stop() with an in-flight write joins cleanly before closing
 *      the fd, and restarting with a different format/size works cleanly.
 *   6. virtualcam_destroy() without a prior virtualcam_stop() joins cleanly. */

/* v4l2-output.c.h needs it (versionsort) before the first system header. */
#define _GNU_SOURCE

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>
#include <limits.h>
#include <time.h>

#include "plugins/linux-v4l2/v4l2-output.c.h"

#define NV12_W 64u
#define NV12_H 32u
#define NV12_FRAME_SIZE (NV12_W * NV12_H * 3u / 2u)
#define NV12_PAD 16u

#define YUYV_W 32u
#define YUYV_H 16u
#define YUYV_FRAME_SIZE (YUYV_W * YUYV_H * 2u)

#define MAX_STORED_FRAMES 8u
#define MAX_FRAME_BYTES 8192u
#define GATE_TIMEOUT_MS 150u
#define WAIT_TIMEOUT_MS 5000u

struct mock_device {
	pthread_mutex_t mutex;
	pthread_cond_t cond;
	bool cond_ready;

	int active;
	int dev_fd;
	dev_t dev_dev;
	ino_t dev_ino;

	uint32_t width;
	uint32_t height;
	uint32_t pixelformat;
	uint32_t expected_frame_size;

	bool hold_next_write;
	bool release_gate;
	bool blocked_now;
	bool gate_timed_out;
	bool in_write;

	size_t chunk_size;
	int eintr_left;
	int fail_writes_left;

	uint32_t write_calls;
	uint32_t failed_writes;
	uint32_t frames_completed;

	size_t cur_off;
	uint8_t cur_buf[MAX_FRAME_BYTES];
	uint8_t stored[MAX_STORED_FRAMES][MAX_FRAME_BYTES];
	uint32_t stored_len[MAX_STORED_FRAMES];
};

static struct mock_device mock;

int __real_ioctl(int fd, unsigned long request, ...);
ssize_t __real_write(int fd, const void *buf, size_t count);

static void timespec_add_ms(struct timespec *ts, uint32_t ms)
{
	clock_gettime(CLOCK_MONOTONIC, ts);
	uint64_t ns = (uint64_t)ts->tv_nsec + (uint64_t)ms * 1000000ULL;
	ts->tv_sec += (time_t)(ns / 1000000000ULL);
	ts->tv_nsec = (long)(ns % 1000000000ULL);
}

static void mock_init_once(void)
{
	if (mock.cond_ready)
		return;
	pthread_mutex_init(&mock.mutex, NULL);
	pthread_condattr_t attr;
	pthread_condattr_init(&attr);
	pthread_condattr_setclock(&attr, CLOCK_MONOTONIC);
	pthread_cond_init(&mock.cond, &attr);
	pthread_condattr_destroy(&attr);
	mock.cond_ready = true;
}

static void mock_reset(uint32_t width, uint32_t height, uint32_t pixelformat, uint32_t frame_size)
{
	mock_init_once();
	pthread_mutex_lock(&mock.mutex);
	__atomic_store_n(&mock.dev_fd, -1, __ATOMIC_RELEASE);
	mock.width = width;
	mock.height = height;
	mock.pixelformat = pixelformat;
	mock.expected_frame_size = frame_size;
	mock.hold_next_write = false;
	mock.release_gate = false;
	mock.blocked_now = false;
	mock.gate_timed_out = false;
	mock.in_write = false;
	mock.chunk_size = 0;
	mock.eintr_left = 0;
	mock.fail_writes_left = 0;
	mock.write_calls = 0;
	mock.failed_writes = 0;
	mock.frames_completed = 0;
	mock.cur_off = 0;
	memset(mock.stored_len, 0, sizeof(mock.stored_len));
	pthread_mutex_unlock(&mock.mutex);
}

int __wrap_ioctl(int fd, unsigned long request, ...)
{
	va_list args;
	va_start(args, request);
	void *arg = va_arg(args, void *);
	va_end(args);

	if (fd >= 0 && __atomic_load_n(&mock.active, __ATOMIC_ACQUIRE)) {
		struct stat st;
		if (fstat(fd, &st) == 0 && st.st_dev == mock.dev_dev && st.st_ino == mock.dev_ino) {
			switch (request) {
			case VIDIOC_QUERYCAP: {
				struct v4l2_capability *cap = (struct v4l2_capability *)arg;
				memset(cap, 0, sizeof(*cap));
				cap->capabilities = V4L2_CAP_VIDEO_OUTPUT | V4L2_CAP_DEVICE_CAPS;
				cap->device_caps = V4L2_CAP_VIDEO_OUTPUT;
				__atomic_store_n(&mock.dev_fd, fd, __ATOMIC_RELEASE);
				return 0;
			}
			case VIDIOC_G_FMT: {
				struct v4l2_format *fmt = (struct v4l2_format *)arg;
				fmt->fmt.pix.width = mock.width;
				fmt->fmt.pix.height = mock.height;
				fmt->fmt.pix.pixelformat = mock.pixelformat;
				return 0;
			}
			case VIDIOC_S_PARM:
				return 0;
			case VIDIOC_S_FMT: {
				struct v4l2_format *fmt = (struct v4l2_format *)arg;
				if (fmt->fmt.pix.pixelformat != mock.pixelformat) {
					errno = EINVAL;
					return -1;
				}
				fmt->fmt.pix.width = mock.width;
				fmt->fmt.pix.height = mock.height;
				fmt->fmt.pix.bytesperline = mock.pixelformat == V4L2_PIX_FMT_NV12 ? mock.width
												  : mock.width * 2u;
				fmt->fmt.pix.sizeimage = mock.expected_frame_size;
				return 0;
			}
			case VIDIOC_STREAMON:
				errno = EINVAL;
				return -1;
			case VIDIOC_STREAMOFF:
				return 0;
			default:
				break;
			}
		}
	}

	return __real_ioctl(fd, request, arg);
}

ssize_t __wrap_write(int fd, const void *buf, size_t count)
{
	if (fd < 0 || fd != __atomic_load_n(&mock.dev_fd, __ATOMIC_ACQUIRE))
		return __real_write(fd, buf, count);

	pthread_mutex_lock(&mock.mutex);
	mock.write_calls++;
	mock.in_write = true;
	pthread_cond_broadcast(&mock.cond);

	if (mock.hold_next_write && mock.cur_off == 0) {
		mock.hold_next_write = false;
		mock.blocked_now = true;
		pthread_cond_broadcast(&mock.cond);

		struct timespec deadline;
		timespec_add_ms(&deadline, GATE_TIMEOUT_MS);
		while (!mock.release_gate) {
			int rc = pthread_cond_timedwait(&mock.cond, &mock.mutex, &deadline);
			if (rc == ETIMEDOUT) {
				mock.gate_timed_out = true;
				break;
			}
		}
		mock.blocked_now = false;
		pthread_cond_broadcast(&mock.cond);
	}

	if (mock.eintr_left > 0) {
		mock.eintr_left--;
		mock.in_write = false;
		pthread_cond_broadcast(&mock.cond);
		pthread_mutex_unlock(&mock.mutex);
		errno = EINTR;
		return -1;
	}

	if (mock.fail_writes_left > 0) {
		mock.fail_writes_left--;
		mock.failed_writes++;
		mock.cur_off = 0;
		mock.in_write = false;
		pthread_cond_broadcast(&mock.cond);
		pthread_mutex_unlock(&mock.mutex);
		errno = EIO;
		return -1;
	}

	size_t n = (mock.chunk_size > 0 && count > mock.chunk_size) ? mock.chunk_size : count;
	size_t avail = (mock.cur_off < MAX_FRAME_BYTES) ? (MAX_FRAME_BYTES - mock.cur_off) : 0;
	size_t copy = n < avail ? n : avail;
	if (copy > 0)
		memcpy(mock.cur_buf + mock.cur_off, buf, copy);
	mock.cur_off += n;

	if (mock.expected_frame_size > 0 && mock.cur_off >= mock.expected_frame_size) {
		if (mock.frames_completed < MAX_STORED_FRAMES) {
			uint32_t save_len = mock.expected_frame_size < MAX_FRAME_BYTES ? mock.expected_frame_size
										       : MAX_FRAME_BYTES;
			memcpy(mock.stored[mock.frames_completed], mock.cur_buf, save_len);
			mock.stored_len[mock.frames_completed] = save_len;
		}
		mock.frames_completed++;
		mock.cur_off = 0;
	}

	mock.in_write = false;
	pthread_cond_broadcast(&mock.cond);
	pthread_mutex_unlock(&mock.mutex);
	return (ssize_t)n;
}

static bool wait_for_blocked(uint32_t timeout_ms)
{
	struct timespec deadline;
	timespec_add_ms(&deadline, timeout_ms);
	pthread_mutex_lock(&mock.mutex);
	while (!mock.blocked_now && !mock.gate_timed_out) {
		if (pthread_cond_timedwait(&mock.cond, &mock.mutex, &deadline) == ETIMEDOUT)
			break;
	}
	bool blocked = mock.blocked_now;
	pthread_mutex_unlock(&mock.mutex);
	return blocked;
}

static void release_write_gate(void)
{
	pthread_mutex_lock(&mock.mutex);
	mock.release_gate = true;
	pthread_cond_broadcast(&mock.cond);
	pthread_mutex_unlock(&mock.mutex);
}

static bool wait_for_frames_completed(uint32_t want, uint32_t timeout_ms)
{
	struct timespec deadline;
	timespec_add_ms(&deadline, timeout_ms);
	pthread_mutex_lock(&mock.mutex);
	while (mock.frames_completed < want) {
		if (pthread_cond_timedwait(&mock.cond, &mock.mutex, &deadline) == ETIMEDOUT)
			break;
	}
	bool ok = mock.frames_completed >= want;
	pthread_mutex_unlock(&mock.mutex);
	return ok;
}

static bool wait_for_failed_writes(uint32_t want, uint32_t timeout_ms)
{
	struct timespec deadline;
	timespec_add_ms(&deadline, timeout_ms);
	pthread_mutex_lock(&mock.mutex);
	while (mock.failed_writes < want) {
		if (pthread_cond_timedwait(&mock.cond, &mock.mutex, &deadline) == ETIMEDOUT)
			break;
	}
	bool ok = mock.failed_writes >= want;
	pthread_mutex_unlock(&mock.mutex);
	return ok;
}

struct test_fixture {
	char dir[64];
	char dev_path[128];
	char *saved_xdg;
};

static void fixture_setup(struct test_fixture *fx)
{
	memset(fx, 0, sizeof(*fx));
	snprintf(fx->dir, sizeof(fx->dir), "/tmp/obs-vcam-async-XXXXXX");
	assert_non_null(mkdtemp(fx->dir));
	snprintf(fx->dev_path, sizeof(fx->dev_path), "%s/video0", fx->dir);
	int fd = open(fx->dev_path, O_CREAT | O_RDWR | O_CLOEXEC, 0600);
	assert_true(fd >= 0);
	struct stat st;
	assert_int_equal(fstat(fd, &st), 0);
	close(fd);

	const char *xdg = getenv("XDG_RUNTIME_DIR");
	fx->saved_xdg = xdg ? strdup(xdg) : NULL;
	unsetenv("XDG_RUNTIME_DIR");

	mock.dev_dev = st.st_dev;
	mock.dev_ino = st.st_ino;
	__atomic_store_n(&mock.active, 1, __ATOMIC_RELEASE);
}

static void fixture_teardown(struct test_fixture *fx)
{
	__atomic_store_n(&mock.active, 0, __ATOMIC_RELEASE);
	__atomic_store_n(&mock.dev_fd, -1, __ATOMIC_RELEASE);

	if (fx->saved_xdg) {
		setenv("XDG_RUNTIME_DIR", fx->saved_xdg, 1);
		free(fx->saved_xdg);
	}
	unlink(fx->dev_path);
	rmdir(fx->dir);
}

static struct virtualcam_data *create_test_vcam(void)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_bool(settings, "audio_enabled", false);
	struct virtualcam_data *vcam = (struct virtualcam_data *)virtualcam_create(settings, NULL);
	obs_data_release(settings);
	assert_non_null(vcam);
	return vcam;
}

static void fill_pattern(uint8_t *buf, size_t len, uint8_t tag)
{
	for (size_t i = 0; i < len; i++)
		buf[i] = (uint8_t)((tag * 37u + (i * 13u)) & 0xFFu);
	if (len >= 2) {
		buf[0] = tag;
		buf[len - 1] = (uint8_t)(tag ^ 0xA5u);
	}
}

static void make_contiguous_nv12_frame(struct video_data *frame, uint8_t *buf, uint8_t tag, uint64_t ts)
{
	memset(frame, 0, sizeof(*frame));
	fill_pattern(buf, NV12_FRAME_SIZE, tag);
	frame->data[0] = buf;
	frame->data[1] = buf + (NV12_W * NV12_H);
	frame->linesize[0] = NV12_W;
	frame->linesize[1] = NV12_W;
	frame->timestamp = ts;
}

/* 1. A stalled write() must not block virtual_video() and burst frames while
 * stalled overwrite the pending slot so only the latest frame drains next. */
static void stalled_write_does_not_block_video_callback(void **state)
{
	(void)state;
	struct test_fixture fx;
	fixture_setup(&fx);
	mock_reset(NV12_W, NV12_H, V4L2_PIX_FMT_NV12, NV12_FRAME_SIZE);

	struct virtualcam_data *vcam = create_test_vcam();
	assert_true(try_connect(vcam, fx.dev_path));

	pthread_mutex_lock(&mock.mutex);
	mock.hold_next_write = true;
	mock.release_gate = false;
	pthread_mutex_unlock(&mock.mutex);

	uint8_t f1[NV12_FRAME_SIZE], f2[NV12_FRAME_SIZE], f3[NV12_FRAME_SIZE], f4[NV12_FRAME_SIZE], f5[NV12_FRAME_SIZE];
	struct video_data v1, v2, v3, v4, v5;
	make_contiguous_nv12_frame(&v1, f1, 1, 1000000ULL);
	make_contiguous_nv12_frame(&v2, f2, 2, 2000000ULL);
	make_contiguous_nv12_frame(&v3, f3, 3, 3000000ULL);
	make_contiguous_nv12_frame(&v4, f4, 4, 4000000ULL);
	make_contiguous_nv12_frame(&v5, f5, 5, 5000000ULL);

	virtualcam_info.raw_video(vcam, &v1);

	pthread_mutex_lock(&mock.mutex);
	bool timed_out_after_f1 = mock.gate_timed_out;
	uint32_t completed_after_f1 = mock.frames_completed;
	pthread_mutex_unlock(&mock.mutex);

	if (timed_out_after_f1 || completed_after_f1 != 0) {
		release_write_gate();
		virtualcam_stop(vcam, 0);
		virtualcam_destroy(vcam);
		fixture_teardown(&fx);
		fprintf(stderr,
			"virtual_video blocked on write(): timed_out=%d completed=%u (expected async handoff)\n",
			(int)timed_out_after_f1, completed_after_f1);
		fail();
	}

	assert_true(wait_for_blocked(WAIT_TIMEOUT_MS));

	/* Submit a burst while the writer thread is stalled inside write(f1). */
	virtualcam_info.raw_video(vcam, &v2);
	virtualcam_info.raw_video(vcam, &v3);
	virtualcam_info.raw_video(vcam, &v4);
	virtualcam_info.raw_video(vcam, &v5);

	pthread_mutex_lock(&mock.mutex);
	bool still_blocked = mock.blocked_now;
	bool any_timeout = mock.gate_timed_out;
	pthread_mutex_unlock(&mock.mutex);
	assert_true(still_blocked);
	assert_false(any_timeout);

	release_write_gate();
	assert_true(wait_for_frames_completed(2, WAIT_TIMEOUT_MS));

	virtualcam_stop(vcam, 0);

	pthread_mutex_lock(&mock.mutex);
	assert_int_equal(mock.frames_completed, 2);
	assert_int_equal(mock.stored_len[0], NV12_FRAME_SIZE);
	assert_int_equal(mock.stored_len[1], NV12_FRAME_SIZE);
	assert_memory_equal(mock.stored[0], f1, NV12_FRAME_SIZE);
	assert_memory_equal(mock.stored[1], f5, NV12_FRAME_SIZE);
	pthread_mutex_unlock(&mock.mutex);

	calldata_t cd = {0};
	virtualcam_stats_proc(vcam, &cd);
	assert_int_equal(calldata_int(&cd, "vcam_frames"), 2);
	assert_int_equal(calldata_int(&cd, "vcam_dropped"), 3);
	calldata_free(&cd);

	virtualcam_destroy(vcam);
	fixture_teardown(&fx);
}

/* 2. When the virtual microphone is active, vcam_sync_flush() called from
 * virtual_audio() must also hand off to the async writer instead of blocking
 * the audio thread on write(). */
static void stalled_write_does_not_block_audio_sync_flush(void **state)
{
	(void)state;
	struct test_fixture fx;
	fixture_setup(&fx);
	mock_reset(NV12_W, NV12_H, V4L2_PIX_FMT_NV12, NV12_FRAME_SIZE);

	int mic[2];
	assert_int_equal(pipe2(mic, O_NONBLOCK | O_CLOEXEC), 0);
	int pipe_sz = fcntl(mic[1], F_SETPIPE_SZ, 1 << 16);
	assert_true(pipe_sz >= (1 << 16));

	struct virtualcam_data *vcam = create_test_vcam();
	assert_true(try_connect(vcam, fx.dev_path));

	pthread_mutex_lock(&vcam->sync.mutex);
	vcam->mic_fifo = mic[1];
	vcam->mic_pipe_size = (size_t)pipe_sz;
	vcam->mic_rate = 48000;
	vcam->mic_lead_ns = 0;
	pthread_mutex_unlock(&vcam->sync.mutex);

	uint8_t f1[NV12_FRAME_SIZE];
	struct video_data v1;
	make_contiguous_nv12_frame(&v1, f1, 42, 1000000000ULL);
	virtual_video(vcam, &v1);

	pthread_mutex_lock(&mock.mutex);
	assert_int_equal(mock.write_calls, 0);
	mock.hold_next_write = true;
	mock.release_gate = false;
	pthread_mutex_unlock(&mock.mutex);

	static float samples[1024 * 2];
	struct audio_data audio = {0};
	audio.data[0] = (uint8_t *)samples;
	audio.frames = 1024;
	audio.timestamp = 1000000000ULL;
	virtual_audio(vcam, &audio);

	pthread_mutex_lock(&mock.mutex);
	bool timed_out = mock.gate_timed_out;
	uint32_t completed = mock.frames_completed;
	pthread_mutex_unlock(&mock.mutex);

	if (timed_out || completed != 0) {
		release_write_gate();
		virtualcam_stop(vcam, 0);
		virtualcam_destroy(vcam);
		close(mic[0]);
		fixture_teardown(&fx);
		fprintf(stderr, "virtual_audio blocked inside vcam_sync_flush write(): timed_out=%d completed=%u\n",
			(int)timed_out, completed);
		fail();
	}

	assert_true(wait_for_blocked(WAIT_TIMEOUT_MS));
	release_write_gate();
	assert_true(wait_for_frames_completed(1, WAIT_TIMEOUT_MS));

	virtualcam_stop(vcam, 0);

	pthread_mutex_lock(&mock.mutex);
	assert_int_equal(mock.frames_completed, 1);
	assert_memory_equal(mock.stored[0], f1, NV12_FRAME_SIZE);
	pthread_mutex_unlock(&mock.mutex);

	virtualcam_destroy(vcam);
	close(mic[0]);
	fixture_teardown(&fx);
}

/* 3. Padded, non-contiguous NV12 planes submitted in a burst while stalled
 * must pack cleanly and deliver exact bytes of the newest frame with O(1)
 * buffering (no unbounded queue growth). */
static void latest_frame_overwrite_preserves_nv12_packing(void **state)
{
	(void)state;
	struct test_fixture fx;
	fixture_setup(&fx);
	mock_reset(NV12_W, NV12_H, V4L2_PIX_FMT_NV12, NV12_FRAME_SIZE);

	struct virtualcam_data *vcam = create_test_vcam();
	assert_true(try_connect(vcam, fx.dev_path));

	static uint8_t y_plane[(NV12_W + NV12_PAD) * NV12_H];
	static uint8_t uv_plane[(NV12_W + NV12_PAD) * (NV12_H / 2u)];
	uint8_t expected_first[NV12_FRAME_SIZE];
	uint8_t expected_last[NV12_FRAME_SIZE];

	pthread_mutex_lock(&mock.mutex);
	mock.hold_next_write = true;
	mock.release_gate = false;
	pthread_mutex_unlock(&mock.mutex);

	const uint32_t total_frames = 51u;
	for (uint32_t idx = 0; idx < total_frames; idx++) {
		memset(y_plane, 0xEE, sizeof(y_plane));
		memset(uv_plane, 0xDD, sizeof(uv_plane));
		uint8_t expected[NV12_FRAME_SIZE];
		size_t out = 0;
		for (uint32_t r = 0; r < NV12_H; r++) {
			for (uint32_t c = 0; c < NV12_W; c++) {
				uint8_t v = (uint8_t)((idx * 17u + r * 3u + c) & 0xFFu);
				y_plane[r * (NV12_W + NV12_PAD) + c] = v;
				expected[out++] = v;
			}
		}
		for (uint32_t r = 0; r < NV12_H / 2u; r++) {
			for (uint32_t c = 0; c < NV12_W; c++) {
				uint8_t v = (uint8_t)((0x80u + idx * 19u + r * 5u + c) & 0xFFu);
				uv_plane[r * (NV12_W + NV12_PAD) + c] = v;
				expected[out++] = v;
			}
		}
		if (idx == 0)
			memcpy(expected_first, expected, NV12_FRAME_SIZE);
		if (idx == total_frames - 1u)
			memcpy(expected_last, expected, NV12_FRAME_SIZE);

		struct video_data frame = {0};
		frame.data[0] = y_plane;
		frame.data[1] = uv_plane;
		frame.linesize[0] = NV12_W + NV12_PAD;
		frame.linesize[1] = NV12_W + NV12_PAD;
		frame.timestamp = (uint64_t)(idx + 1u) * 16666667ULL;

		virtualcam_info.raw_video(vcam, &frame);
		if (idx == 0) {
			pthread_mutex_lock(&mock.mutex);
			bool timed_out = mock.gate_timed_out;
			pthread_mutex_unlock(&mock.mutex);
			if (timed_out) {
				release_write_gate();
				virtualcam_stop(vcam, 0);
				virtualcam_destroy(vcam);
				fixture_teardown(&fx);
				fprintf(stderr, "first padded NV12 frame blocked virtual_video()\n");
				fail();
			}
			assert_true(wait_for_blocked(WAIT_TIMEOUT_MS));
		}
	}

	release_write_gate();
	assert_true(wait_for_frames_completed(2, WAIT_TIMEOUT_MS));
	virtualcam_stop(vcam, 0);

	pthread_mutex_lock(&mock.mutex);
	assert_int_equal(mock.frames_completed, 2);
	assert_memory_equal(mock.stored[0], expected_first, NV12_FRAME_SIZE);
	assert_memory_equal(mock.stored[1], expected_last, NV12_FRAME_SIZE);
	pthread_mutex_unlock(&mock.mutex);

	calldata_t cd = {0};
	virtualcam_stats_proc(vcam, &cd);
	assert_int_equal(calldata_int(&cd, "vcam_frames"), 2);
	assert_int_equal(calldata_int(&cd, "vcam_dropped"), (long long)(total_frames - 2u));
	calldata_free(&cd);

	virtualcam_destroy(vcam);
	fixture_teardown(&fx);
}

/* 4. Short writes, EINTR retries, and transient EIO errors on the writer
 * thread must preserve frame bytes and recover on the next frame. */
static void short_writes_eintr_and_errors_handled_cleanly(void **state)
{
	(void)state;
	struct test_fixture fx;
	fixture_setup(&fx);
	mock_reset(NV12_W, NV12_H, V4L2_PIX_FMT_NV12, NV12_FRAME_SIZE);

	struct virtualcam_data *vcam = create_test_vcam();
	assert_true(try_connect(vcam, fx.dev_path));

	pthread_mutex_lock(&mock.mutex);
	mock.chunk_size = 500;
	mock.eintr_left = 2;
	pthread_mutex_unlock(&mock.mutex);

	uint8_t fa[NV12_FRAME_SIZE], fb[NV12_FRAME_SIZE], fc[NV12_FRAME_SIZE];
	struct video_data va, vb, vc;
	make_contiguous_nv12_frame(&va, fa, 11, 1000000ULL);
	make_contiguous_nv12_frame(&vb, fb, 22, 2000000ULL);
	make_contiguous_nv12_frame(&vc, fc, 33, 3000000ULL);

	virtualcam_info.raw_video(vcam, &va);
	assert_true(wait_for_frames_completed(1, WAIT_TIMEOUT_MS));

	pthread_mutex_lock(&mock.mutex);
	mock.chunk_size = 0;
	mock.eintr_left = 0;
	mock.fail_writes_left = 1;
	pthread_mutex_unlock(&mock.mutex);

	virtualcam_info.raw_video(vcam, &vb);
	assert_true(wait_for_failed_writes(1, WAIT_TIMEOUT_MS));

	virtualcam_info.raw_video(vcam, &vc);
	assert_true(wait_for_frames_completed(2, WAIT_TIMEOUT_MS));

	virtualcam_stop(vcam, 0);

	pthread_mutex_lock(&mock.mutex);
	assert_int_equal(mock.frames_completed, 2);
	assert_memory_equal(mock.stored[0], fa, NV12_FRAME_SIZE);
	assert_memory_equal(mock.stored[1], fc, NV12_FRAME_SIZE);
	pthread_mutex_unlock(&mock.mutex);

	calldata_t cd = {0};
	virtualcam_stats_proc(vcam, &cd);
	assert_int_equal(calldata_int(&cd, "vcam_frames"), 2);
	assert_int_equal(calldata_int(&cd, "vcam_dropped"), 1);
	calldata_free(&cd);

	virtualcam_destroy(vcam);
	fixture_teardown(&fx);
}

struct stop_thread_args {
	struct virtualcam_data *vcam;
	bool done;
	pthread_mutex_t mutex;
	pthread_cond_t cond;
};

static void *stop_vcam_worker(void *arg)
{
	struct stop_thread_args *st = (struct stop_thread_args *)arg;
	virtualcam_stop(st->vcam, 0);
	pthread_mutex_lock(&st->mutex);
	st->done = true;
	pthread_cond_broadcast(&st->cond);
	pthread_mutex_unlock(&st->mutex);
	return NULL;
}

/* 5. Stopping while a write is in flight joins cleanly before closing the fd,
 * and restarting with a different format and frame size writes exact bytes. */
static void stop_in_flight_and_restart_with_new_format(void **state)
{
	(void)state;
	struct test_fixture fx;
	fixture_setup(&fx);
	mock_reset(NV12_W, NV12_H, V4L2_PIX_FMT_NV12, NV12_FRAME_SIZE);

	struct virtualcam_data *vcam = create_test_vcam();
	assert_true(try_connect(vcam, fx.dev_path));

	pthread_mutex_lock(&mock.mutex);
	mock.hold_next_write = true;
	mock.release_gate = false;
	pthread_mutex_unlock(&mock.mutex);

	uint8_t f1[NV12_FRAME_SIZE], f2[NV12_FRAME_SIZE];
	struct video_data v1, v2;
	make_contiguous_nv12_frame(&v1, f1, 71, 1000000ULL);
	make_contiguous_nv12_frame(&v2, f2, 72, 2000000ULL);

	virtualcam_info.raw_video(vcam, &v1);
	pthread_mutex_lock(&mock.mutex);
	bool timed_out = mock.gate_timed_out;
	pthread_mutex_unlock(&mock.mutex);
	if (timed_out) {
		release_write_gate();
		virtualcam_stop(vcam, 0);
		virtualcam_destroy(vcam);
		fixture_teardown(&fx);
		fprintf(stderr, "virtual_video blocked before stop_in_flight test\n");
		fail();
	}
	assert_true(wait_for_blocked(WAIT_TIMEOUT_MS));
	/* Queue a pending frame before stopping. */
	virtualcam_info.raw_video(vcam, &v2);

	struct stop_thread_args st = {.vcam = vcam, .done = false};
	pthread_mutex_init(&st.mutex, NULL);
	pthread_cond_init(&st.cond, NULL);
	pthread_t stopper;
	assert_int_equal(pthread_create(&stopper, NULL, stop_vcam_worker, &st), 0);

	/* Give stop a moment to request shutdown, then release the in-flight write. */
	os_sleep_ms(10);
	release_write_gate();
	assert_int_equal(pthread_join(stopper, NULL), 0);
	pthread_cond_destroy(&st.cond);
	pthread_mutex_destroy(&st.mutex);

	assert_int_equal(vcam->device, -1);
	pthread_mutex_lock(&mock.mutex);
	assert_true(mock.frames_completed >= 1);
	assert_memory_equal(mock.stored[0], f1, NV12_FRAME_SIZE);
	pthread_mutex_unlock(&mock.mutex);

	/* Restart with YUYV and a different resolution/frame size. */
	mock_reset(YUYV_W, YUYV_H, V4L2_PIX_FMT_YUYV, YUYV_FRAME_SIZE);
	assert_true(try_connect(vcam, fx.dev_path));
	assert_false(vcam->nv12);
	assert_int_equal(vcam->frame_size, YUYV_FRAME_SIZE);

	uint8_t yuyv_buf[YUYV_FRAME_SIZE];
	fill_pattern(yuyv_buf, YUYV_FRAME_SIZE, 99);
	struct video_data vy = {0};
	vy.data[0] = yuyv_buf;
	vy.linesize[0] = YUYV_W * 2u;
	vy.timestamp = 9000000ULL;

	virtualcam_info.raw_video(vcam, &vy);
	assert_true(wait_for_frames_completed(1, WAIT_TIMEOUT_MS));
	virtualcam_stop(vcam, 0);

	pthread_mutex_lock(&mock.mutex);
	assert_int_equal(mock.frames_completed, 1);
	assert_int_equal(mock.stored_len[0], YUYV_FRAME_SIZE);
	assert_memory_equal(mock.stored[0], yuyv_buf, YUYV_FRAME_SIZE);
	pthread_mutex_unlock(&mock.mutex);

	virtualcam_destroy(vcam);
	fixture_teardown(&fx);
}

/* 6. Destroying a running virtualcam without calling virtualcam_stop() first
 * must still stop and join the writer thread cleanly without leaks or UAF. */
static void destroy_without_stop_joins_writer_cleanly(void **state)
{
	(void)state;
	struct test_fixture fx;
	fixture_setup(&fx);
	mock_reset(NV12_W, NV12_H, V4L2_PIX_FMT_NV12, NV12_FRAME_SIZE);

	struct virtualcam_data *vcam = create_test_vcam();
	assert_true(try_connect(vcam, fx.dev_path));

	uint8_t f1[NV12_FRAME_SIZE];
	struct video_data v1;
	make_contiguous_nv12_frame(&v1, f1, 55, 1000000ULL);
	virtualcam_info.raw_video(vcam, &v1);
	assert_true(wait_for_frames_completed(1, WAIT_TIMEOUT_MS));

	virtualcam_destroy(vcam);

	pthread_mutex_lock(&mock.mutex);
	assert_int_equal(mock.frames_completed, 1);
	assert_memory_equal(mock.stored[0], f1, NV12_FRAME_SIZE);
	pthread_mutex_unlock(&mock.mutex);

	fixture_teardown(&fx);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(stalled_write_does_not_block_video_callback),
		cmocka_unit_test(stalled_write_does_not_block_audio_sync_flush),
		cmocka_unit_test(latest_frame_overwrite_preserves_nv12_packing),
		cmocka_unit_test(short_writes_eintr_and_errors_handled_cleanly),
		cmocka_unit_test(stop_in_flight_and_restart_with_new_format),
		cmocka_unit_test(destroy_without_stop_joins_writer_cleanly),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
