#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>
/* cmocka 2 has a macro of this name, the output has a function. */
#undef stop

#include <stdio.h>
#include <string.h>

#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-function"
#endif
#include "plugins/obs-ffmpeg/obs-ffmpeg-mpegts.c.h"
#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

/* A stop of the SRT/RIST output sends everything up to the stop time
 * (obs-rust/obs-studio#8307).
 *
 * The output closed the connection at once: it dropped what was queued and
 * what the encoder still held, so the last second of each stream was missing.
 *
 * The real output code runs here, with its write thread and FFmpeg's MPEG-TS
 * muxer. The linker's --wrap replaces libsrt's srt_send(), which counts the
 * video frames it is given, and can be blocked or fail. No network. */

OBS_DECLARE_MODULE()

const char *obs_module_text(const char *name)
{
	return name;
}

/* Default visibility, see test_srt_open_close.c. */
#define WRAP __attribute__((visibility("default")))

#define FPS 30
#define FIRST_FRAME_USEC 1000000000LL
#define FRAME_USEC(n) (FIRST_FRAME_USEC + (int64_t)(n) * 1000000 / FPS)
#define WAIT_MS 5000
#define LATENCY_MS 60
#define LONG_LATENCY_MS 4000

enum network { NETWORK_OK, NETWORK_BLOCKED, NETWORK_BROKEN };

static volatile long network;
static volatile long latency_ms;
static volatile long video_frames_sent;
static volatile long sends;
static volatile long closed;
static volatile long sends_after_close;
static volatile long stop_signals;
static volatile long stop_code;
static volatile long last_error;
static uint64_t last_send_ns;
static uint64_t close_ns;
static os_event_t *stopped;

/* Each MPEG-TS packet is 188 bytes. A video frame starts in a packet of the
 * video PID with the payload_unit_start_indicator. */
static void count_video_frames(const uint8_t *data, int len)
{
	for (; len >= 188; data += 188, len -= 188) {
		const int pid = (data[1] & 0x1f) << 8 | data[2];
		if (data[0] == 0x47 && pid == 0x100 && (data[1] & 0x40))
			os_atomic_inc_long(&video_frames_sent);
	}
}

WRAP int __wrap_srt_send(SRTSOCKET u, const char *buf, int len);
WRAP int __wrap_srt_send(SRTSOCKET u, const char *buf, int len)
{
	UNUSED_PARAMETER(u);
	os_atomic_inc_long(&sends);
	if (os_atomic_load_long(&closed))
		os_atomic_inc_long(&sends_after_close);
	switch (os_atomic_load_long(&network)) {
	case NETWORK_BLOCKED:
		os_atomic_set_long(&last_error, SRT_EASYNCSND);
		return SRT_ERROR;
	case NETWORK_BROKEN:
		os_atomic_set_long(&last_error, SRT_ECONNLOST);
		return SRT_ERROR;
	}
	last_send_ns = os_gettime_ns();
	count_video_frames((const uint8_t *)buf, len);
	return len;
}

WRAP int __wrap_srt_epoll_wait(int eid, SRTSOCKET *readfds, int *rnum, SRTSOCKET *writefds, int *wnum,
			       int64_t msTimeOut, SYSSOCKET *lrfds, int *lrnum, SYSSOCKET *lwfds, int *lwnum);
WRAP int __wrap_srt_epoll_wait(int eid, SRTSOCKET *readfds, int *rnum, SRTSOCKET *writefds, int *wnum,
			       int64_t msTimeOut, SYSSOCKET *lrfds, int *lrnum, SYSSOCKET *lwfds, int *lwnum)
{
	UNUSED_PARAMETER(eid);
	UNUSED_PARAMETER(readfds);
	UNUSED_PARAMETER(rnum);
	UNUSED_PARAMETER(writefds);
	UNUSED_PARAMETER(wnum);
	UNUSED_PARAMETER(msTimeOut);
	UNUSED_PARAMETER(lrfds);
	UNUSED_PARAMETER(lrnum);
	UNUSED_PARAMETER(lwfds);
	UNUSED_PARAMETER(lwnum);
	if (os_atomic_load_long(&network) != NETWORK_BLOCKED)
		return 1;
	os_sleep_ms(1);
	os_atomic_set_long(&last_error, SRT_ETIMEOUT);
	return -1;
}

WRAP int __wrap_srt_getlasterror(int *errno_loc);
WRAP int __wrap_srt_getlasterror(int *errno_loc)
{
	if (errno_loc)
		*errno_loc = 0;
	return (int)os_atomic_load_long(&last_error);
}

WRAP SRT_SOCKSTATUS __wrap_srt_getsockstate(SRTSOCKET u);
WRAP SRT_SOCKSTATUS __wrap_srt_getsockstate(SRTSOCKET u)
{
	UNUSED_PARAMETER(u);
	return os_atomic_load_long(&network) == NETWORK_BROKEN ? SRTS_BROKEN : SRTS_CONNECTED;
}

WRAP int __wrap_srt_getsockflag(SRTSOCKET u, SRT_SOCKOPT opt, void *optval, int *optlen);
WRAP int __wrap_srt_getsockflag(SRTSOCKET u, SRT_SOCKOPT opt, void *optval, int *optlen)
{
	UNUSED_PARAMETER(u);
	assert_int_equal(opt, SRTO_PEERLATENCY);
	assert_int_equal(*optlen, sizeof(int));
	*(int *)optval = (int)os_atomic_load_long(&latency_ms);
	return 0;
}

WRAP int __wrap_srt_bstats(SRTSOCKET u, SRT_TRACEBSTATS *perf, int clear);
WRAP int __wrap_srt_bstats(SRTSOCKET u, SRT_TRACEBSTATS *perf, int clear)
{
	UNUSED_PARAMETER(u);
	UNUSED_PARAMETER(clear);
	memset(perf, 0, sizeof(*perf));
	return 0;
}

WRAP int __wrap_srt_epoll_release(int eid);
WRAP int __wrap_srt_epoll_release(int eid)
{
	UNUSED_PARAMETER(eid);
	return 0;
}

WRAP int __wrap_srt_close(SRTSOCKET u);
WRAP int __wrap_srt_close(SRTSOCKET u)
{
	UNUSED_PARAMETER(u);
	close_ns = os_gettime_ns();
	os_atomic_set_long(&closed, 1);
	return 0;
}

WRAP int __wrap_srt_cleanup(void);
WRAP int __wrap_srt_cleanup(void)
{
	return 0;
}

WRAP uint64_t __wrap_obs_output_get_pause_offset(obs_output_t *output);
WRAP uint64_t __wrap_obs_output_get_pause_offset(obs_output_t *output)
{
	UNUSED_PARAMETER(output);
	return 0;
}

WRAP void __wrap_obs_output_signal_stop(obs_output_t *output, int code);
WRAP void __wrap_obs_output_signal_stop(obs_output_t *output, int code)
{
	UNUSED_PARAMETER(output);
	os_atomic_set_long(&stop_code, code);
	os_atomic_inc_long(&stop_signals);
	os_event_signal(stopped);
}

/* A connected output, as ffmpeg_mpegts_finalize() and start() leave it. */
static int setup(void **state)
{
	network = NETWORK_OK;
	latency_ms = LATENCY_MS;
	last_send_ns = close_ns = 0;
	video_frames_sent = sends = closed = sends_after_close = stop_signals = 0;
	stop_code = 1000;
	last_error = SRT_SUCCESS;
	assert_int_equal(os_event_init(&stopped, OS_EVENT_TYPE_MANUAL), 0);

	struct ffmpeg_output *stream = ffmpeg_mpegts_create(NULL, NULL);
	assert_non_null(stream);
	struct ffmpeg_data *data = &stream->ff_data;
	data->config.is_srt = true;
	data->config.url = "srt://test";
	assert_true(avformat_alloc_output_context2(&data->output, NULL, "mpegts", NULL) >= 0);
	data->video = avformat_new_stream(data->output, NULL);
	data->video->codecpar->codec_type = AVMEDIA_TYPE_VIDEO;
	data->video->codecpar->codec_id = AV_CODEC_ID_MPEG2VIDEO;
	data->video_ctx = avcodec_alloc_context3(NULL);
	data->video_ctx->time_base = (AVRational){1, FPS};
	data->audio_infos = calloc(1, sizeof(struct ffmpeg_audio_info));

	URLContext *h = av_mallocz(sizeof(*h));
	SRTContext *s = av_mallocz(sizeof(*s));
	h->priv_data = s;
	h->max_packet_size = 1316;
	h->interrupt_callback.callback = connect_interrupted;
	h->interrupt_callback.opaque = stream;
	s->fd = 42;
	s->eid = 7;
	s->srt_started = true;
	s->time = obs_ffmpeg_host_wall_time();
	stream->h = h;
	stream->has_connected = true;
	assert_int_equal(allocate_custom_aviocontext(stream, false), 0);
	*state = stream;
	return 0;
}

static void begin(struct ffmpeg_output *stream)
{
	assert_true(avformat_write_header(stream->ff_data.output, NULL) >= 0);
	stream->ff_data.initialized = true;
	stream->got_headers = true;
	assert_int_equal(pthread_create(&stream->write_thread, NULL, write_thread, stream), 0);
	stream->write_thread_active = true;
	os_atomic_set_bool(&stream->running, true);
}

static int teardown(void **state)
{
	ffmpeg_mpegts_destroy(*state);
	os_event_destroy(stopped);
	return 0;
}

static void give_frames(struct ffmpeg_output *stream, int first, int end)
{
	uint8_t data[400] = {0, 0, 1, 0xb3};
	for (int i = first; i < end; i++) {
		struct encoder_packet packet = {
			.data = data,
			.size = sizeof(data),
			.pts = i,
			.dts = i,
			.timebase_num = 1,
			.timebase_den = FPS,
			.type = OBS_ENCODER_VIDEO,
			.keyframe = i == 0,
			.dts_usec = (int64_t)i * 1000000 / FPS,
			.sys_dts_usec = FRAME_USEC(i),
		};
		ffmpeg_mpegts_data(stream, &packet);
	}
}

static void check_stopped(int code)
{
	assert_int_equal(os_event_timedwait(stopped, WAIT_MS), 0);
	assert_int_equal(os_atomic_load_long(&stop_code), code);
	assert_int_equal(os_atomic_load_long(&stop_signals), 1);
}

/* The encoder is 30 frames behind when the stop comes. They belong to the
 * stream, and the first frame at the stop time ends it. */
static void frames_before_the_stop_time_are_sent(void **state)
{
	struct ffmpeg_output *stream = *state;
	begin(stream);
	give_frames(stream, 0, 60);
	ffmpeg_mpegts_stop(stream, (uint64_t)FRAME_USEC(90) * 1000);
	give_frames(stream, 60, 100);
	check_stopped(OBS_OUTPUT_SUCCESS);
	assert_int_equal(os_atomic_load_long(&video_frames_sent), 90);
	assert_int_equal(os_atomic_load_long(&closed), 1);
}

/* An SRT receiver drops what it has not given out yet when the connection
 * closes, so the last packets get the latency of the connection first. */
static void last_packets_get_time_to_arrive(void **state)
{
	struct ffmpeg_output *stream = *state;
	begin(stream);
	give_frames(stream, 0, 60);
	ffmpeg_mpegts_stop(stream, (uint64_t)FRAME_USEC(60) * 1000);
	give_frames(stream, 60, 61);
	check_stopped(OBS_OUTPUT_SUCCESS);
	assert_true(close_ns >= last_send_ns + LATENCY_MS * 1000000ULL);
}

/* With a long latency a forced stop does not wait for it. */
static void forced_stop_ends_that_wait(void **state)
{
	struct ffmpeg_output *stream = *state;
	os_atomic_set_long(&latency_ms, LONG_LATENCY_MS);
	begin(stream);
	give_frames(stream, 0, 60);
	ffmpeg_mpegts_stop(stream, (uint64_t)FRAME_USEC(60) * 1000);
	give_frames(stream, 60, 61);
	const uint64_t before = os_gettime_ns();
	ffmpeg_mpegts_stop(stream, 0);
	check_stopped(OBS_OUTPUT_SUCCESS);
	assert_true(os_gettime_ns() - before < LONG_LATENCY_MS / 2 * 1000000ULL);
}

/* The network is slower than the encoder: what is queued is sent too. The
 * packets after the end do not wait for that. */
static void queued_frames_are_sent(void **state)
{
	struct ffmpeg_output *stream = *state;
	begin(stream);
	os_atomic_set_long(&network, NETWORK_BLOCKED);
	give_frames(stream, 0, 60);
	ffmpeg_mpegts_stop(stream, (uint64_t)FRAME_USEC(90) * 1000);
	give_frames(stream, 60, 100);
	assert_int_equal(os_atomic_load_long(&stop_signals), 0);
	os_atomic_set_long(&network, NETWORK_OK);
	check_stopped(OBS_OUTPUT_SUCCESS);
	assert_int_equal(os_atomic_load_long(&video_frames_sent), 90);
}

/* A second stop does not cut the first one short. */
static void second_stop_changes_nothing(void **state)
{
	struct ffmpeg_output *stream = *state;
	begin(stream);
	give_frames(stream, 0, 60);
	ffmpeg_mpegts_stop(stream, (uint64_t)FRAME_USEC(90) * 1000);
	give_frames(stream, 60, 70);
	ffmpeg_mpegts_stop(stream, (uint64_t)FRAME_USEC(95) * 1000);
	give_frames(stream, 70, 100);
	check_stopped(OBS_OUTPUT_SUCCESS);
	assert_int_equal(os_atomic_load_long(&video_frames_sent), 90);
}

/* A forced stop ends at once, with no further packet, and is no error. */
static void forced_stop_does_not_wait(void **state)
{
	struct ffmpeg_output *stream = *state;
	begin(stream);
	give_frames(stream, 0, 60);
	ffmpeg_mpegts_stop(stream, 0);
	check_stopped(OBS_OUTPUT_SUCCESS);
}

/* A forced stop ends a stop that waits for packets, or for the network. */
static void forced_stop_ends_a_waiting_stop(void **state)
{
	struct ffmpeg_output *stream = *state;
	begin(stream);
	give_frames(stream, 0, 60);
	ffmpeg_mpegts_stop(stream, (uint64_t)FRAME_USEC(90) * 1000);
	ffmpeg_mpegts_stop(stream, 0);
	check_stopped(OBS_OUTPUT_SUCCESS);
}

static void forced_stop_ends_a_blocked_stop(void **state)
{
	struct ffmpeg_output *stream = *state;
	begin(stream);
	os_atomic_set_long(&network, NETWORK_BLOCKED);
	give_frames(stream, 0, 60);
	ffmpeg_mpegts_stop(stream, (uint64_t)FRAME_USEC(90) * 1000);
	give_frames(stream, 60, 100);
	ffmpeg_mpegts_stop(stream, 0);
	check_stopped(OBS_OUTPUT_SUCCESS);
}

/* The connection breaks while the output stops: it stops, and does not ask
 * for a reconnect. */
static void broken_connection_while_stopping(void **state)
{
	struct ffmpeg_output *stream = *state;
	begin(stream);
	give_frames(stream, 0, 60);
	ffmpeg_mpegts_stop(stream, (uint64_t)FRAME_USEC(90) * 1000);
	os_atomic_set_long(&network, NETWORK_BROKEN);
	give_frames(stream, 60, 100);
	check_stopped(OBS_OUTPUT_SUCCESS);
}

/* Control: without a stop it does. */
static void broken_connection_is_reported(void **state)
{
	struct ffmpeg_output *stream = *state;
	begin(stream);
	os_atomic_set_long(&network, NETWORK_BROKEN);
	give_frames(stream, 0, 60);
	check_stopped(OBS_OUTPUT_DISCONNECTED);
}

/* What FFmpeg still holds goes out before the connection is closed and
 * freed. The end of a stream that has no header yet does not flush it. */
static void close_sends_the_rest_first(void **state)
{
	struct ffmpeg_output *stream = *state;
	uint8_t data[188] = {0x47};
	avio_write(stream->s, data, sizeof(data));
	assert_int_equal(os_atomic_load_long(&sends), 0);
	ffmpeg_mpegts_data_free(stream, &stream->ff_data);
	assert_int_equal(os_atomic_load_long(&closed), 1);
	assert_int_equal(os_atomic_load_long(&sends), 1);
	assert_int_equal(os_atomic_load_long(&sends_after_close), 0);
	assert_null(stream->h);
	assert_null(stream->s);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(frames_before_the_stop_time_are_sent, setup, teardown),
		cmocka_unit_test_setup_teardown(last_packets_get_time_to_arrive, setup, teardown),
		cmocka_unit_test_setup_teardown(forced_stop_ends_that_wait, setup, teardown),
		cmocka_unit_test_setup_teardown(queued_frames_are_sent, setup, teardown),
		cmocka_unit_test_setup_teardown(second_stop_changes_nothing, setup, teardown),
		cmocka_unit_test_setup_teardown(forced_stop_does_not_wait, setup, teardown),
		cmocka_unit_test_setup_teardown(forced_stop_ends_a_waiting_stop, setup, teardown),
		cmocka_unit_test_setup_teardown(forced_stop_ends_a_blocked_stop, setup, teardown),
		cmocka_unit_test_setup_teardown(broken_connection_while_stopping, setup, teardown),
		cmocka_unit_test_setup_teardown(broken_connection_is_reported, setup, teardown),
		cmocka_unit_test_setup_teardown(close_sends_the_rest_first, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
