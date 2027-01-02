/* A stream whose encoder reports no header data must not reconnect again and
 * again (#8033).
 *
 * The RTMP send thread cannot send the headers then. It took that for a lost
 * connection and stopped with OBS_OUTPUT_DISCONNECTED, so OBS connected again
 * and failed in the same way, without a reason in the log or for the user.
 * Another connection does not help: it is an encoder error.
 *
 * The test builds the real rtmp-stream.c into this executable and runs its
 * send thread on one end of a socket pair, as test_rtmp_send_thread_leak.c
 * does. The other end plays the server. The output and encoders are small
 * fakes, so no network, display or encoder is needed. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include <signal.h>
#include <sys/socket.h>
#include <unistd.h>

/* Route the libobs calls the send thread makes to the fakes below. The rest
 * of rtmp-stream.c links against libobs as usual. */
#define obs_output_get_name fake_output_get_name
#define obs_output_get_video_encoder2 fake_output_get_video_encoder2
#define obs_output_get_audio_encoder fake_output_get_audio_encoder
#define obs_output_set_last_error fake_output_set_last_error
#define obs_output_signal_stop fake_output_signal_stop
#define obs_output_end_data_capture fake_output_end_data_capture
#define obs_encoder_get_extra_data fake_encoder_get_extra_data
#define obs_encoder_get_name fake_encoder_get_name
#define obs_encoder_video fake_encoder_video
#define video_output_get_info fake_video_output_get_info

#include "rtmp-stream.c"

const char *obs_module_text(const char *lookup)
{
	return lookup;
}

/* ------------------------------------------------------------------------- */
/* fakes */

#define TRACKS 2

struct fake_encoder {
	const char *name;
	bool no_header;
	bool unusable;
};

static struct fake_encoder video[TRACKS];
static struct fake_encoder audio[TRACKS];
static int fake_output; /* only its address is used */
static int fake_video;  /* only its address is used */

static int stop_code;
static char last_error[512];
static char errors[1024];
static os_event_t *thread_done;
static os_event_t *thread_finished;

/* An H.264 header: SPS and PPS in Annex B. */
static uint8_t video_extra[] = {0,    0, 0, 1, 0x67, 0x64, 0,    0x1f, 0xac, 0xd9, 0x40,
				0x50, 0, 0, 0, 1,    0x68, 0xeb, 0xe3, 0xcb, 0x22, 0xc0};
/* An AAC AudioSpecificConfig. */
static uint8_t audio_extra[] = {0x11, 0x90};

const char *fake_output_get_name(const obs_output_t *output)
{
	(void)output;
	return "stream";
}

obs_encoder_t *fake_output_get_video_encoder2(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx < TRACKS ? (obs_encoder_t *)&video[idx] : NULL;
}

obs_encoder_t *fake_output_get_audio_encoder(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx < TRACKS ? (obs_encoder_t *)&audio[idx] : NULL;
}

void fake_output_set_last_error(obs_output_t *output, const char *message)
{
	(void)output;
	snprintf(last_error, sizeof(last_error), "%s", message);
}

void fake_output_signal_stop(obs_output_t *output, int code)
{
	(void)output;
	stop_code = code;
	os_event_signal(thread_done);
}

void fake_output_end_data_capture(obs_output_t *output)
{
	(void)output;
	stop_code = OBS_OUTPUT_SUCCESS;
	os_event_signal(thread_done);
}

bool fake_encoder_get_extra_data(const obs_encoder_t *encoder, uint8_t **extra_data, size_t *size)
{
	const struct fake_encoder *fake = (const struct fake_encoder *)encoder;
	if (fake->no_header)
		return false;
	const bool is_audio = fake == &audio[0] || fake == &audio[1];
	*extra_data = is_audio ? audio_extra : video_extra;
	*size = fake->unusable ? 0 : is_audio ? sizeof(audio_extra) : sizeof(video_extra);
	return true;
}

const char *fake_encoder_get_name(const obs_encoder_t *encoder)
{
	return ((const struct fake_encoder *)encoder)->name;
}

video_t *fake_encoder_video(const obs_encoder_t *encoder)
{
	(void)encoder;
	return (video_t *)&fake_video;
}

const struct video_output_info *fake_video_output_get_info(const video_t *unused)
{
	(void)unused;
	static const struct video_output_info info = {.colorspace = VIDEO_CS_709};
	return &info;
}

static void keep_errors(int level, const char *format, va_list args, void *unused)
{
	(void)unused;
	if (level != LOG_ERROR)
		return;
	const size_t used = strlen(errors);
	vsnprintf(errors + used, sizeof(errors) - used, format, args);
}

/* ------------------------------------------------------------------------- */
/* helpers */

static int setup(void **state)
{
	(void)state;
	video[0] = (struct fake_encoder){.name = "video A"};
	video[1] = (struct fake_encoder){.name = "video B"};
	audio[0] = (struct fake_encoder){.name = "audio A"};
	audio[1] = (struct fake_encoder){.name = "audio B"};
	stop_code = 1;
	last_error[0] = 0;
	errors[0] = 0;
	base_set_log_handler(keep_errors, NULL);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	base_set_log_handler(NULL, NULL);
	return 0;
}

/* An encoder packet the way libobs hands it to an output: its data is
 * reference counted (a long in front of the data, see
 * obs_encoder_packet_release()), and the queue holds one reference. */
static void queue_video_packet(struct rtmp_stream *stream)
{
	static const uint8_t frame[] = {0, 0, 0, 1, 0x65, 0x88, 0x84, 0x00, 0x33, 0xff};
	long *refs = bmalloc(sizeof(long) + sizeof(frame));
	*refs = 1;
	memcpy(refs + 1, frame, sizeof(frame));

	struct encoder_packet packet = {
		.type = OBS_ENCODER_VIDEO,
		.data = (uint8_t *)(refs + 1),
		.size = sizeof(frame),
		.timebase_num = 1,
		.timebase_den = 30,
		.keyframe = true,
	};

	pthread_mutex_lock(&stream->packets_mutex);
	deque_push_back(&stream->packets, &packet, sizeof(packet));
	pthread_mutex_unlock(&stream->packets_mutex);
	os_sem_post(stream->send_sem);
}

/* The thread still uses the stream after its stop notification. */
static void *send_thread_to_completion(void *data)
{
	send_thread(data);
	os_event_signal(thread_finished);
	return NULL;
}

/* Runs the send thread with one packet until it stops by itself. `server_gone`
 * closes the connection first. */
static void run_stream(bool server_gone)
{
	const long allocs_before = bnum_allocs();

	struct rtmp_stream *stream = bzalloc(sizeof(*stream));
	stream->output = (obs_output_t *)&fake_output;
	for (size_t i = 0; i < TRACKS; i++) {
		stream->video_codec[i] = CODEC_H264;
		stream->audio_codec[i] = AUDIO_CODEC_AAC;
	}
	/* left from an earlier stream of the same output */
	stream->encoder_without_header = (const obs_encoder_t *)&video[1];
	dstr_copy(&stream->path, "rtmp://127.0.0.1/live");
	assert_int_equal(pthread_mutex_init(&stream->packets_mutex, NULL), 0);
	assert_int_equal(pthread_mutex_init(&stream->dbr_mutex, NULL), 0);
	assert_int_equal(os_event_init(&stream->stop_event, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_sem_init(&stream->send_sem, 0), 0);
	assert_int_equal(os_event_init(&thread_done, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&thread_finished, OS_EVENT_TYPE_MANUAL), 0);

	RTMP_Init(&stream->rtmp);
	int sv[2];
	assert_int_equal(socketpair(AF_UNIX, SOCK_STREAM, 0, sv), 0);
	stream->rtmp.m_sb.sb_socket = sv[0];
	if (server_gone)
		close(sv[1]);

	queue_video_packet(stream);
	assert_int_equal(pthread_create(&stream->send_thread, NULL, send_thread_to_completion, stream), 0);
	/* The thread detaches itself when it stops by itself. */
	assert_int_equal(os_event_timedwait(thread_done, 10000), 0);
	assert_int_equal(os_event_timedwait(thread_finished, 10000), 0);
	if (!server_gone)
		close(sv[1]);

	fprintf(stderr, "stop code %d, error \"%s\", log: %s\n", stop_code, last_error, errors[0] ? errors : "nothing");

	RTMP_TLS_Free(&stream->rtmp);
	free_packets(stream);
	deque_free(&stream->packets);
	deque_free(&stream->dbr_frames);
	dstr_free(&stream->path);
	os_sem_destroy(stream->send_sem);
	os_event_destroy(stream->stop_event);
	os_event_destroy(thread_done);
	os_event_destroy(thread_finished);
	pthread_mutex_destroy(&stream->dbr_mutex);
	pthread_mutex_destroy(&stream->packets_mutex);
	bfree(stream);

	assert_int_equal(bnum_allocs() - allocs_before, 0);
}

/* The stream stops for good, and the log and the user get the encoder. */
static void check_encoder_error(const struct fake_encoder *encoder)
{
	run_stream(false);
	assert_int_equal(stop_code, OBS_OUTPUT_ENCODE_ERROR);
	assert_non_null(strstr(last_error, encoder->name));
	assert_non_null(strstr(errors, encoder->name));
}

/* ------------------------------------------------------------------------- */
/* cases */

static void video_encoder_without_header(void **state)
{
	(void)state;
	video[0].no_header = true;
	check_encoder_error(&video[0]);
}

static void second_video_encoder_without_header(void **state)
{
	(void)state;
	video[1].no_header = true;
	check_encoder_error(&video[1]);
}

static void audio_encoder_without_header(void **state)
{
	(void)state;
	audio[0].no_header = true;
	check_encoder_error(&audio[0]);
}

static void second_audio_encoder_without_header(void **state)
{
	(void)state;
	audio[1].no_header = true;
	check_encoder_error(&audio[1]);
}

/* Data that no header can be built from (#7862). */
static void video_encoder_with_unusable_data(void **state)
{
	(void)state;
	video[0].unusable = true;
	check_encoder_error(&video[0]);
}

/* Guard: a server that is gone while the headers are sent is a lost
 * connection, and OBS connects again. */
static void lost_connection_is_no_encoder_error(void **state)
{
	(void)state;
	run_stream(true);
	assert_int_equal(stop_code, OBS_OUTPUT_DISCONNECTED);
	assert_string_equal(errors, "");
}

int main(void)
{
	/* Like OBS: a write to a closed connection fails instead of killing
	 * the process. */
	signal(SIGPIPE, SIG_IGN);

	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(video_encoder_without_header, setup, teardown),
		cmocka_unit_test_setup_teardown(second_video_encoder_without_header, setup, teardown),
		cmocka_unit_test_setup_teardown(audio_encoder_without_header, setup, teardown),
		cmocka_unit_test_setup_teardown(second_audio_encoder_without_header, setup, teardown),
		cmocka_unit_test_setup_teardown(video_encoder_with_unusable_data, setup, teardown),
		cmocka_unit_test_setup_teardown(lost_connection_is_no_encoder_error, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
