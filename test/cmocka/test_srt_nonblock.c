#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>
#include <obs-module.h>
#include "obs-ffmpeg-url.h"
#include <srt/srt.h>

/* Drive the actual setup and write paths without a peer or a blocking send. */
enum { INITIAL = 1, ACCEPTED = 2 };
static struct {
	int fail_fd;
	SRT_SOCKOPT fail_option;
	bool async_send[3];
	int closes[3];
	int polls;
	int waits;
	int sends;
	int unsafe_sends;
} trace;

static int set_option(SRTSOCKET fd, SRT_SOCKOPT option, const void *value)
{
	if (fd == trace.fail_fd && option == trace.fail_option)
		return SRT_ERROR;
	if (option == SRTO_SNDSYN)
		trace.async_send[fd] = *(const int *)value == 0;
	return 0;
}

static int record_send(SRTSOCKET fd, int size)
{
	trace.sends++;
	if (!trace.async_send[fd])
		trace.unsafe_sends++;
	return size;
}

static int last_error(int *os_error)
{
	if (os_error)
		*os_error = 0;
	return SRT_EINVOP;
}

static int result(int value, ...)
{
	return value;
}

#define srt_create_socket() INITIAL
#define srt_accept(...) result(ACCEPTED, __VA_ARGS__)
#define srt_close(fd) result(0, trace.closes[fd]++)
#define srt_setsockopt(fd, level, option, value, length) result(set_option(fd, option, value), level, length)
#define srt_getsockopt(fd, level, option, value, length) result(0, fd, level, option, memset(value, 0, (size_t)*(length)))
#define srt_getlasterror last_error
#define srt_getlasterror_str() "injected option failure"
#define srt_bind(...) result(0, __VA_ARGS__)
#define srt_listen(...) result(0, __VA_ARGS__)
#define srt_connect(...) result(0, __VA_ARGS__)
#define srt_getsockstate(...) ((SRT_SOCKSTATUS)result(SRTS_CONNECTED, __VA_ARGS__))
#define srt_epoll_create() (++trace.polls)
#define srt_epoll_add_usock(...) result(0, __VA_ARGS__)
#define srt_epoll_release(eid) result(0, eid, --trace.polls)
#define srt_epoll_wait(...) result(++trace.waits, __VA_ARGS__)
#define srt_send(fd, buf, size) result(record_send(fd, size), buf)

#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-function"
#include "obs-ffmpeg-srt.h"
#pragma GCC diagnostic pop

static void exercise(enum SRTMode mode, int fail_fd, SRT_SOCKOPT option)
{
	memset(&trace, 0, sizeof(trace));
	trace.fail_fd = fail_fd;
	trace.fail_option = option;
	SRTContext s = {.fd = SRT_INVALID_SOCK, .eid = -1};
	URLContext h = {.priv_data = &s};
	libsrt_set_defaults(&s);
	s.mode = mode;
	s.localip = "127.0.0.1";
	s.localport = "9000";
	s.time = obs_ffmpeg_host_wall_time();
	int ret = libsrt_setup(&h, "srt://127.0.0.1:9000");
	if (!ret) {
		const uint8_t packet[] = {0x47};
		trace.waits = 0;
		assert_int_equal(libsrt_write(&h, packet, sizeof(packet)), sizeof(packet));
		assert_int_equal(trace.waits, 0);
		assert_int_equal(s.fd, mode == SRT_MODE_LISTENER ? ACCEPTED : INITIAL);
		srt_epoll_release(s.eid);
		srt_close(s.fd);
	}
	assert_int_equal(trace.unsafe_sends, 0);
	assert_int_equal(trace.sends, fail_fd ? 0 : 1);
	assert_int_equal(trace.polls, 0);
	assert_int_equal(trace.closes[INITIAL], 1);
	assert_int_equal(trace.closes[ACCEPTED], mode == SRT_MODE_LISTENER && fail_fd != INITIAL);
	if (fail_fd) {
		assert_true(ret < 0);
		assert_int_equal(s.fd, SRT_INVALID_SOCK);
		assert_int_equal(s.eid, -1);
		assert_int_equal(s.last_error.srt_error_code, SRT_EINVOP);
		assert_int_equal(s.last_error.obs_output_error_number, OBS_OUTPUT_ERROR);
	} else {
		assert_int_equal(ret, 0);
	}
}

static void initial_failure(void **state)
{
	(void)state;
	exercise(SRT_MODE_CALLER, INITIAL, SRTO_SNDSYN);
	exercise(SRT_MODE_RENDEZVOUS, INITIAL, SRTO_SNDSYN);
	exercise(SRT_MODE_LISTENER, INITIAL, SRTO_SNDSYN);
	exercise(SRT_MODE_CALLER, INITIAL, SRTO_RCVSYN);
}

static void accepted_failure(void **state)
{
	(void)state;
	exercise(SRT_MODE_LISTENER, ACCEPTED, SRTO_SNDSYN);
	exercise(SRT_MODE_LISTENER, ACCEPTED, SRTO_RCVSYN);
}

static void success(void **state)
{
	(void)state;
	exercise(SRT_MODE_CALLER, 0, SRTO_SNDSYN);
	exercise(SRT_MODE_RENDEZVOUS, 0, SRTO_SNDSYN);
	exercise(SRT_MODE_LISTENER, 0, SRTO_SNDSYN);
}

int main(void)
{
	const struct CMUnitTest tests[] = {cmocka_unit_test(initial_failure), cmocka_unit_test(accepted_failure),
					   cmocka_unit_test(success)};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
