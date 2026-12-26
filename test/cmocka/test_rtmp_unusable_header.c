/* An encoder's header data that no codec header can be built from (#7862).
 *
 * The RTMP output sent a tag with a wrong size, or an empty one. H.264 and HEVC
 * cannot be decoded without a header, so the stream ends with an encoder error
 * and a message for the user. It is no disconnect, which would connect again
 * and fail again. AV1 packets can carry the sequence header themselves, so an
 * AV1 stream goes on. Every header that worked before still has to.
 *
 * The real rtmp-stream.c runs its send thread on one end of a socket pair. The
 * other end reads what a server would get. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include <signal.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>

/* The libobs calls of the send thread go to the fakes below. */
#define obs_output_get_name fake_output_get_name
#define obs_output_get_video_encoder2 fake_output_get_video_encoder2
#define obs_output_get_audio_encoder fake_output_get_audio_encoder
#define obs_output_set_last_error fake_output_set_last_error
#define obs_output_signal_stop fake_output_signal_stop
#define obs_output_end_data_capture fake_output_end_data_capture
#define obs_encoder_get_extra_data fake_encoder_get_extra_data
#define obs_encoder_video fake_encoder_video
#define video_output_get_info fake_video_output_get_info

#include "rtmp-stream.c"

#include "codec-header-fixture.h"

const char *obs_module_text(const char *lookup)
{
	return lookup;
}

#define NO_STOP 1 /* no stop code: those are 0 and below */

static int fake_output;      /* only its address is used */
static int fake_encoders[2]; /* only their addresses are used */
static int fake_video;       /* only its address is used */
static const struct header_case *tracks[2];
static int stop_code;
static char last_error[256];
static os_event_t *thread_finished;

const char *fake_output_get_name(const obs_output_t *output)
{
	(void)output;
	return "header test";
}

obs_encoder_t *fake_output_get_video_encoder2(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx < 2 && tracks[idx] ? (obs_encoder_t *)&fake_encoders[idx] : NULL;
}

obs_encoder_t *fake_output_get_audio_encoder(const obs_output_t *output, size_t idx)
{
	(void)output;
	(void)idx;
	return NULL;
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
}

void fake_output_end_data_capture(obs_output_t *output)
{
	(void)output;
	stop_code = OBS_OUTPUT_SUCCESS;
}

bool fake_encoder_get_extra_data(const obs_encoder_t *encoder, uint8_t **extra_data, size_t *size)
{
	const struct header_case *track = tracks[encoder == (obs_encoder_t *)&fake_encoders[1]];

	*extra_data = (uint8_t *)(uintptr_t)header_data(track, size);
	return true;
}

video_t *fake_encoder_video(const obs_encoder_t *encoder)
{
	(void)encoder;
	return (video_t *)&fake_video;
}

const struct video_output_info *fake_video_output_get_info(const video_t *video)
{
	(void)video;
	static const struct video_output_info info = {.colorspace = VIDEO_CS_709};
	return &info;
}

static void queue_frame(struct rtmp_stream *stream, const char *codec)
{
	uint8_t frame[32];
	const size_t size = marked_frame(codec, frame);

	/* refcounted packet data, see obs_encoder_packet_release() */
	long *refs = bmalloc(sizeof(long) + size);
	*refs = 1;
	memcpy(refs + 1, frame, size);

	struct encoder_packet packet = {
		.type = OBS_ENCODER_VIDEO,
		.data = (uint8_t *)(refs + 1),
		.size = size,
		.timebase_num = 1,
		.timebase_den = 30,
		.keyframe = true,
	};
	pthread_mutex_lock(&stream->packets_mutex);
	deque_push_back(&stream->packets, &packet, sizeof(packet));
	pthread_mutex_unlock(&stream->packets_mutex);
	os_sem_post(stream->send_sem);
}

static void *send_thread_to_completion(void *data)
{
	send_thread(data);
	os_event_signal(thread_finished);
	return NULL;
}

/* Streams one key frame of the encoders `first` and `second` (or NULL). Returns
 * whether the frame reached the server; stop_code is NO_STOP while the stream
 * ran until the test ended it. */
static bool stream_one_frame(const struct header_case *first, const struct header_case *second)
{
	const long allocs = bnum_allocs();

	tracks[0] = first;
	tracks[1] = second;
	stop_code = NO_STOP;
	last_error[0] = 0;

	struct rtmp_stream *stream = bzalloc(sizeof(*stream));
	stream->output = (obs_output_t *)&fake_output;
	for (size_t i = 0; i < 2; i++)
		stream->video_codec[i] = tracks[i] ? to_video_type(tracks[i]->codec) : CODEC_NONE;
	dstr_copy(&stream->path, "rtmp://127.0.0.1/live");
	assert_int_equal(pthread_mutex_init(&stream->packets_mutex, NULL), 0);
	assert_int_equal(pthread_mutex_init(&stream->dbr_mutex, NULL), 0);
	assert_int_equal(os_event_init(&stream->stop_event, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_sem_init(&stream->send_sem, 0), 0);
	assert_int_equal(os_event_init(&thread_finished, OS_EVENT_TYPE_MANUAL), 0);

	RTMP_Init(&stream->rtmp);
	int sockets[2];
	assert_int_equal(socketpair(AF_UNIX, SOCK_STREAM, 0, sockets), 0);
	stream->rtmp.m_sb.sb_socket = sockets[0];
	const struct timeval timeout = {.tv_sec = 10};
	assert_int_equal(setsockopt(sockets[1], SOL_SOCKET, SO_RCVTIMEO, &timeout, sizeof(timeout)), 0);

	queue_frame(stream, first->codec);
	assert_int_equal(pthread_create(&stream->send_thread, NULL, send_thread_to_completion, stream), 0);

	/* until the frame is there, or the output has closed the connection */
	static uint8_t received[65536];
	size_t num = 0;
	bool arrived = false;
	ssize_t got = 1;
	while (!arrived && got > 0) {
		got = read(sockets[1], received + num, sizeof(received) - num);
		if (got > 0)
			num += (size_t)got;
		arrived = contains(received, num, FRAME_MARK, 8);
	}
	assert_true(got >= 0); /* else the timeout */

	bool detached = !arrived;
	if (arrived) {
		assert_int_equal(stop_code, NO_STOP);
		os_event_signal(stream->stop_event);
		os_sem_post(stream->send_sem);
		while (got > 0)
			got = read(sockets[1], received, sizeof(received));
	}
	assert_int_equal(got, 0); /* the socket is closed */
	assert_int_equal(os_event_timedwait(thread_finished, 10000), 0);
	if (!detached)
		pthread_join(stream->send_thread, NULL);
	assert_false(active(stream));
	assert_int_equal(stream->packets.size, 0);

	close(sockets[1]);
	RTMP_TLS_Free(&stream->rtmp);
	deque_free(&stream->packets);
	deque_free(&stream->dbr_frames);
	dstr_free(&stream->path);
	os_sem_destroy(stream->send_sem);
	os_event_destroy(stream->stop_event);
	os_event_destroy(thread_finished);
	pthread_mutex_destroy(&stream->dbr_mutex);
	pthread_mutex_destroy(&stream->packets_mutex);
	bfree(stream);
	assert_int_equal(bnum_allocs(), allocs);
	return arrived;
}

/* Prints what is wrong, so that one run shows every case. */
static int check(const struct header_case *first, const struct header_case *second, bool runs)
{
	const struct header_case *c = second ? second : first;
	const bool ran = stream_one_frame(first, second);
	const bool right = runs ? ran && stop_code == OBS_OUTPUT_SUCCESS && !*last_error
				: !ran && stop_code == OBS_OUTPUT_ENCODE_ERROR &&
					   strcmp(last_error, "VideoHeaderUnusable") == 0;
	if (!right)
		print_error("%s, %s, track %d: the stream %s, stop code %d, error \"%s\"\n", c->codec, c->name,
			    second ? 1 : 0, ran ? "ran" : "did not run", stop_code, last_error);
	return right ? 0 : 1;
}

static void usable_headers_stream(void **state)
{
	(void)state;
	int wrong = 0;

	for (size_t i = 0; i < CASES(usable_headers); i++) {
		wrong += check(&usable_headers[i], NULL, true);
		wrong += check(&usable_headers[0], &usable_headers[i], true);
	}
	assert_int_equal(wrong, 0);
}

static void unusable_headers_end_the_stream(void **state)
{
	(void)state;
	int wrong = 0;

	for (size_t i = 0; i < CASES(unusable_headers); i++) {
		const bool av1 = strcmp(unusable_headers[i].codec, "av1") == 0;

		wrong += check(&unusable_headers[i], NULL, av1);
		wrong += check(&usable_headers[0], &unusable_headers[i], av1);
	}
	assert_int_equal(wrong, 0);
}

int main(void)
{
	/* as in OBS: a write to a closed connection fails, and no more */
	signal(SIGPIPE, SIG_IGN);

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(usable_headers_stream),
		cmocka_unit_test(unusable_headers_end_the_stream),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
