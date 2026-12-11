#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>

#include <string.h>

#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-function"
#endif
#include "obs-ffmpeg-srt.h"
#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

/* libsrt_write() should attempt a non-blocking srt_send() optimistically before
 * falling back to srt_epoll_wait() when the send buffer is full
 * (SRT_EASYNCSND). Calling srt_epoll_wait() unconditionally before every 1316B
 * packet adds ~4,750 extra syscalls/sec at 50 Mbps (#6574). */

static int send_calls;
static int epoll_wait_calls;
static int fake_send_results[4];
static int fake_send_errors[4];
static int fake_last_error;
static int fake_epoll_result;
static int interrupt_flag;

static int test_interrupt_cb(void *opaque)
{
	(void)opaque;
	return interrupt_flag;
}

__attribute__((visibility("default"))) int __wrap_srt_send(SRTSOCKET u, const char *buf, int len)
{
	(void)u;
	(void)buf;
	int idx = send_calls < 4 ? send_calls : 3;
	send_calls++;
	if (fake_send_results[idx] < 0) {
		fake_last_error = fake_send_errors[idx];
		return SRT_ERROR;
	}
	return fake_send_results[idx] > 0 ? fake_send_results[idx] : len;
}

__attribute__((visibility("default"))) int __wrap_srt_epoll_wait(int eid, SRTSOCKET *readfds, int *rnum,
								 SRTSOCKET *writefds, int *wnum, int64_t msTimeOut,
								 SYSSOCKET *lrfds, int *lrnum, SYSSOCKET *lwfds,
								 int *lwnum)
{
	(void)eid;
	(void)readfds;
	(void)rnum;
	(void)writefds;
	(void)wnum;
	(void)msTimeOut;
	(void)lrfds;
	(void)lrnum;
	(void)lwfds;
	(void)lwnum;
	epoll_wait_calls++;
	if (fake_epoll_result < 0) {
		fake_last_error = SRT_ETIMEOUT;
		return -1;
	}
	return 1;
}

__attribute__((visibility("default"))) int __wrap_srt_getlasterror(int *errno_loc)
{
	if (errno_loc)
		*errno_loc = 0;
	return fake_last_error;
}

static void reset_fakes(void)
{
	send_calls = 0;
	epoll_wait_calls = 0;
	memset(fake_send_results, 0, sizeof(fake_send_results));
	memset(fake_send_errors, 0, sizeof(fake_send_errors));
	fake_last_error = SRT_SUCCESS;
	fake_epoll_result = 1;
	interrupt_flag = 0;
}

static void init_ctx(URLContext *h, SRTContext *s)
{
	memset(h, 0, sizeof(*h));
	memset(s, 0, sizeof(*s));
	h->priv_data = s;
	h->rw_timeout = 1000000;
	h->interrupt_callback.callback = test_interrupt_cb;
	s->fd = 42;
	s->eid = 7;
	s->time = obs_ffmpeg_host_wall_time();
}

static void writable_socket_skips_epoll_wait(void **state)
{
	(void)state;
	reset_fakes();

	URLContext h;
	SRTContext s;
	init_ctx(&h, &s);

	const uint8_t payload[1316] = {0x47};
	int ret = libsrt_write(&h, payload, (int)sizeof(payload));
	assert_int_equal(ret, (int)sizeof(payload));
	assert_int_equal(send_calls, 1);
	assert_int_equal(epoll_wait_calls, 0);
}

static void asyncsnd_waits_once_and_retries_send(void **state)
{
	(void)state;
	reset_fakes();
	fake_send_results[0] = -1;
	fake_send_errors[0] = SRT_EASYNCSND;
	fake_send_results[1] = 1316;

	URLContext h;
	SRTContext s;
	init_ctx(&h, &s);

	const uint8_t payload[1316] = {0x47};
	int ret = libsrt_write(&h, payload, (int)sizeof(payload));
	assert_int_equal(ret, 1316);
	assert_int_equal(send_calls, 2);
	assert_int_equal(epoll_wait_calls, 1);
}

static void fatal_send_error_does_not_wait(void **state)
{
	(void)state;
	reset_fakes();
	fake_send_results[0] = -1;
	fake_send_errors[0] = SRT_ECONNLOST;

	URLContext h;
	SRTContext s;
	init_ctx(&h, &s);

	const uint8_t payload[1316] = {0x47};
	int ret = libsrt_write(&h, payload, (int)sizeof(payload));
	assert_true(ret < 0);
	assert_int_equal(send_calls, 1);
	assert_int_equal(epoll_wait_calls, 0);
}

static void interrupted_write_exits_before_send(void **state)
{
	(void)state;
	reset_fakes();
	interrupt_flag = 1;

	URLContext h;
	SRTContext s;
	init_ctx(&h, &s);

	const uint8_t payload[1316] = {0x47};
	int ret = libsrt_write(&h, payload, (int)sizeof(payload));
	assert_int_equal(ret, AVERROR_EXIT);
	assert_int_equal(send_calls, 0);
	assert_int_equal(epoll_wait_calls, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(writable_socket_skips_epoll_wait),
		cmocka_unit_test(asyncsnd_waits_once_and_retries_send),
		cmocka_unit_test(fatal_send_error_does_not_wait),
		cmocka_unit_test(interrupted_write_exits_before_send),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
