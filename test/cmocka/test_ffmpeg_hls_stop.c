/* How the HLS output ends (#8440), with the real private output callbacks and a fake
 * helper that is slow, fails to read, or exits with an error.
 *
 * At a stop, the packets that are still queued must reach the helper. The thread that
 * delivers packets is the encoder's, which other outputs share, so it must not wait for
 * the helper. The output reports its end exactly once. */
#include "obs-ffmpeg-hls-mux.c.h"
#include "obs-ffmpeg-mux.c.h"
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
/* cmocka 2 defines it, and it would replace the member of obs_output_info. */
#undef stop

#define PACKETS 8
/* A helper that is never released goes on after this, so a broken stop fails the test
 * instead of hanging it. */
#define HELPER_BLOCK_MS 2000

enum helper { READS, FAILS_TO_READ, EXITS_WITH_ERROR };

static enum helper helper;
static pthread_t producer;
static os_event_t *first_write, *release_helper, *finished;
static volatile long writes, errors, ends, closes;
static volatile long code;
static volatile bool bad_packet, blocked_producer;
/* The output's last error: a key of the locale, or NULL. Only the write thread sets it. */
static const char *last_error;

const char *obs_module_text(const char *key)
{
	return key;
}

const char *obs_encoder_get_codec(const obs_encoder_t *encoder)
{
	(void)encoder;
	return "test";
}

size_t os_process_pipe_write(os_process_pipe_t *pipe, const uint8_t *data, size_t size)
{
	(void)pipe;
	if (pthread_equal(producer, pthread_self()))
		os_atomic_set_bool(&blocked_producer, true);

	const long index = os_atomic_inc_long(&writes) - 1;
	if (!index) {
		os_event_signal(first_write);
		os_event_timedwait(release_helper, HELPER_BLOCK_MS);
	}

	struct ffm_packet_info info;
	if (size != sizeof(info) + 1)
		return 0;
	memcpy(&info, data, sizeof(info));
	if (info.dts != index || data[sizeof(info)] != (uint8_t)index)
		os_atomic_set_bool(&bad_packet, true);
	return helper == FAILS_TO_READ ? 0 : size;
}

int os_process_pipe_destroy(os_process_pipe_t *pipe)
{
	if (!pipe)
		return 0;
	/* It waits for the helper to exit. */
	if (pthread_equal(producer, pthread_self()))
		os_atomic_set_bool(&blocked_producer, true);
	os_atomic_inc_long(&closes);
	return helper == EXITS_WITH_ERROR ? FFM_ERROR : FFM_SUCCESS;
}

size_t os_process_pipe_read_err(os_process_pipe_t *pipe, uint8_t *data, size_t size)
{
	(void)pipe;
	(void)data;
	(void)size;
	return 0;
}

void obs_output_set_last_error(obs_output_t *output, const char *message)
{
	(void)output;
	last_error = message;
}

const char *obs_output_get_last_error(obs_output_t *output)
{
	(void)output;
	return last_error;
}

void obs_output_signal_stop(obs_output_t *output, int error)
{
	(void)output;
	os_atomic_set_long(&code, error);
	os_atomic_inc_long(&errors);
	os_event_signal(finished);
}

void obs_output_end_data_capture(obs_output_t *output)
{
	(void)output;
	os_atomic_inc_long(&ends);
	os_event_signal(finished);
}

static void send_packet(struct ffmpeg_muxer *stream, int index)
{
	long *refs = bmalloc(sizeof(long) + 1);
	*refs = 1;
	struct encoder_packet packet = {.data = (uint8_t *)(refs + 1),
					.size = 1,
					.type = OBS_ENCODER_VIDEO,
					.pts = index,
					.dts = index,
					.sys_dts_usec = index,
					.timebase_den = 1,
					.keyframe = index == 0};
	*packet.data = (uint8_t)index;
	ffmpeg_hls_mux_data(stream, &packet);
	obs_encoder_packet_release(&packet);
}

/* What ffmpeg_hls_mux_start() sets up, without a service and its encoders. */
static struct ffmpeg_muxer *start(enum helper kind)
{
	helper = kind;
	writes = errors = ends = closes = code = 0;
	bad_packet = blocked_producer = false;
	last_error = NULL;
	producer = pthread_self();
	assert_int_equal(os_event_init(&first_write, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&release_helper, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&finished, OS_EVENT_TYPE_MANUAL), 0);

	struct ffmpeg_muxer *stream = ffmpeg_hls_mux_create(NULL, NULL);
	assert_non_null(stream);
	stream->is_hls = stream->sent_headers = true;
	stream->pipe = (os_process_pipe_t *)stream;
	output_stop_reset(&stream->stop_state);
	os_atomic_set_bool(&stream->active, true);
	os_atomic_set_bool(&stream->capturing, true);
	assert_int_equal(pthread_create(&stream->mux_thread, NULL, hls_write_thread, stream), 0);
	stream->mux_thread_joinable = true;
	return stream;
}

/* All packets, of which the helper is still reading the first. */
static void queue_packets(struct ffmpeg_muxer *stream)
{
	for (int i = 0; i < PACKETS; i++)
		send_packet(stream, i);
	assert_int_equal(os_event_timedwait(first_write, 5000), 0);
}

static void finish(struct ffmpeg_muxer *stream)
{
	os_event_signal(release_helper);
	assert_int_equal(os_event_timedwait(finished, 5000), 0);
	ffmpeg_hls_mux_destroy(stream);
	os_event_destroy(first_write);
	os_event_destroy(release_helper);
	os_event_destroy(finished);
	assert_false(bad_packet);
	assert_int_equal(closes, 1);
}

static void a_stop_writes_what_is_queued(void **state)
{
	(void)state;
	struct ffmpeg_muxer *stream = start(READS);
	queue_packets(stream);
	ffmpeg_hls_muxer.stop(stream, PACKETS * 1000);
	/* At the stop time: it ends the output and is not written. */
	send_packet(stream, PACKETS);
	finish(stream);
	assert_int_equal(writes, PACKETS);
	assert_int_equal(ends, 1);
	assert_int_equal(errors, 0);
	assert_null(last_error);
}

static void a_stop_does_not_hold_up_the_encoder(void **state)
{
	(void)state;
	struct ffmpeg_muxer *stream = start(READS);
	queue_packets(stream);
	ffmpeg_hls_muxer.stop(stream, PACKETS * 1000);
	const uint64_t before = os_gettime_ns();
	send_packet(stream, PACKETS);
	const uint64_t waited_ms = (os_gettime_ns() - before) / 1000000;
	finish(stream);
	/* The helper was still blocked, for up to HELPER_BLOCK_MS. */
	assert_true(waited_ms < HELPER_BLOCK_MS / 2);
	assert_false(blocked_producer);
}

static void a_forced_stop_discards_the_queue(void **state)
{
	(void)state;
	struct ffmpeg_muxer *stream = start(READS);
	queue_packets(stream);
	ffmpeg_hls_muxer.stop(stream, 0);
	send_packet(stream, PACKETS);
	finish(stream);
	assert_int_equal(writes, 1);
	assert_int_equal(ends, 1);
	assert_int_equal(errors, 0);
	assert_null(last_error);
}

static void a_helper_that_fails_at_the_end_is_reported(void **state)
{
	(void)state;
	struct ffmpeg_muxer *stream = start(EXITS_WITH_ERROR);
	queue_packets(stream);
	ffmpeg_hls_muxer.stop(stream, PACKETS * 1000);
	send_packet(stream, PACKETS);
	finish(stream);
	assert_int_equal(writes, PACKETS);
	assert_int_equal(ends, 0);
	assert_int_equal(errors, 1);
	/* Not OBS_OUTPUT_DISCONNECTED, which would reconnect a stream the user stopped. */
	assert_int_equal(code, OBS_OUTPUT_ERROR);
	assert_non_null(last_error);
	assert_string_equal(last_error, "HlsStreamIncomplete");
}

static void a_failed_write_is_reported_once(void **state)
{
	(void)state;
	struct ffmpeg_muxer *stream = start(FAILS_TO_READ);
	queue_packets(stream);
	finish(stream);
	assert_int_equal(writes, 1);
	assert_int_equal(ends, 0);
	assert_int_equal(errors, 1);
	assert_int_equal(code, OBS_OUTPUT_ERROR);
	assert_non_null(last_error);
	assert_string_equal(last_error, "HlsStreamIncomplete");
}

static void a_stop_that_takes_too_long_is_reported(void **state)
{
	(void)state;
	struct ffmpeg_muxer *stream = start(READS);
	queue_packets(stream);
	ffmpeg_hls_muxer.stop(stream, PACKETS * 1000);
	send_packet(stream, PACKETS);
	/* The time is up while the helper still reads the first packet. */
	pthread_mutex_lock(&stream->write_mutex);
	stream->hls_deadline = os_gettime_ns();
	pthread_mutex_unlock(&stream->write_mutex);
	finish(stream);
	assert_int_equal(writes, 1);
	assert_int_equal(ends, 0);
	assert_int_equal(errors, 1);
	assert_int_equal(code, OBS_OUTPUT_ERROR);
	assert_non_null(last_error);
	assert_string_equal(last_error, "HlsStreamIncomplete");
}

static void an_encoder_error_is_reported_after_the_queue(void **state)
{
	(void)state;
	struct ffmpeg_muxer *stream = start(READS);
	queue_packets(stream);
	ffmpeg_hls_mux_data(stream, NULL);
	finish(stream);
	assert_int_equal(writes, PACKETS);
	assert_int_equal(ends, 0);
	assert_int_equal(errors, 1);
	assert_int_equal(code, OBS_OUTPUT_ENCODE_ERROR);
}

/* libobs ends an output that never got a packet itself (#3739). */
static void an_output_without_packets_closes_silently(void **state)
{
	(void)state;
	struct ffmpeg_muxer *stream = start(READS);
	hls_join(stream);
	assert_int_equal(ends + errors, 0);
	assert_false(active(stream));
	os_event_signal(finished);
	finish(stream);
	assert_int_equal(writes, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(a_stop_writes_what_is_queued),
		cmocka_unit_test(a_stop_does_not_hold_up_the_encoder),
		cmocka_unit_test(a_forced_stop_discards_the_queue),
		cmocka_unit_test(a_helper_that_fails_at_the_end_is_reported),
		cmocka_unit_test(a_failed_write_is_reported_once),
		cmocka_unit_test(a_stop_that_takes_too_long_is_reported),
		cmocka_unit_test(an_encoder_error_is_reported_after_the_queue),
		cmocka_unit_test(an_output_without_packets_closes_silently),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
