/* The low-latency write ring counts every audio track's bitrate.
 *
 * With the new socket loop on, init_send() sizes the RTMP write ring from
 * the sum of the video and audio encoder bitrates (128 bytes per kbps, at
 * least 128 KiB). The audio loop asked for audio encoder 0 on every one of
 * its MAX_OUTPUT_AUDIO_ENCODERS passes, so with multitrack audio the ring
 * counted track 0 six times and never saw the other tracks.
 *
 * The test builds the real rtmp-stream.c into this executable and calls
 * init_send() on a stream with the socket loop on. The output, encoders and
 * socket calls are small fakes: the send thread is never started, and the
 * socket loop "fails" to start right after the ring is sized, so no network
 * or thread is involved.
 */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <pthread.h>
#include <stdio.h>

int fake_pthread_create(pthread_t *thread, const pthread_attr_t *attr, void *(*start)(void *), void *arg);

#define obs_output_get_name fake_output_get_name
#define obs_output_get_audio_encoder fake_output_get_audio_encoder
#define obs_output_get_video_encoder2 fake_output_get_video_encoder2
#define obs_encoder_get_settings fake_encoder_get_settings
#define rtmp_host_set_nonblocking fake_host_set_nonblocking
#define rtmp_host_start_socket_loop fake_host_start_socket_loop
#define pthread_create fake_pthread_create

#include "rtmp-stream.c"

#undef pthread_create

const char *obs_module_text(const char *lookup)
{
	return lookup;
}

/* ------------------------------------------------------------------------- */
/* fakes */

struct fake_encoder {
	long bitrate;
};

static int fake_output; /* only its address is used */
static struct fake_encoder video_encoder;
static struct fake_encoder audio_encoders[MAX_OUTPUT_AUDIO_ENCODERS];
static size_t audio_tracks;
static bool send_thread_requested;

#define FAKE_OUTPUT ((obs_output_t *)&fake_output)

/* init_send() starts the send thread first; the ring is what is under test,
 * so record the request and start nothing. */
int fake_pthread_create(pthread_t *thread, const pthread_attr_t *attr, void *(*start)(void *), void *arg)
{
	(void)thread;
	(void)attr;
	(void)arg;
	if (start == send_thread) {
		send_thread_requested = true;
		return 0;
	}
	return pthread_create(thread, attr, start, arg);
}

const char *fake_output_get_name(const obs_output_t *output)
{
	(void)output;
	return "ring test";
}

obs_encoder_t *fake_output_get_video_encoder2(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx == 0 ? (obs_encoder_t *)&video_encoder : NULL;
}

obs_encoder_t *fake_output_get_audio_encoder(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx < audio_tracks ? (obs_encoder_t *)&audio_encoders[idx] : NULL;
}

obs_data_t *fake_encoder_get_settings(const obs_encoder_t *encoder)
{
	const struct fake_encoder *enc = (const struct fake_encoder *)encoder;
	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, "bitrate", enc->bitrate);
	return settings;
}

int fake_host_set_nonblocking(uintptr_t sock)
{
	(void)sock;
	return 0;
}

/* Called right after the ring is sized: stop init_send() there. */
bool fake_host_start_socket_loop(struct rtmp_stream *stream)
{
	(void)stream;
	return false;
}

/* ------------------------------------------------------------------------- */
/* helpers */

/* Runs init_send() with the socket loop on and returns the ring capacity. */
static size_t ring_capacity(long video_kbps, const long *audio_kbps, size_t tracks)
{
	video_encoder.bitrate = video_kbps;
	audio_tracks = tracks;
	for (size_t i = 0; i < tracks; i++)
		audio_encoders[i].bitrate = audio_kbps[i];
	send_thread_requested = false;

	struct rtmp_stream *stream = bzalloc(sizeof(*stream));
	stream->output = FAKE_OUTPUT;
	stream->new_socket_loop = true;
	assert_int_equal(os_event_init(&stream->send_thread_signaled_exit, OS_EVENT_TYPE_MANUAL), 0);

	assert_int_equal(init_send(stream), OBS_OUTPUT_ERROR);
	assert_true(send_thread_requested);
	assert_non_null(stream->write_ring.buf);
	size_t capacity = stream->write_ring.capacity;

	bfree(stream->write_ring.buf);
	os_sem_destroy(stream->send_sem);
	os_event_destroy(stream->send_thread_signaled_exit);
	bfree(stream);
	return capacity;
}

/* ------------------------------------------------------------------------- */
/* cases */

/* The report: video plus three audio tracks of different bitrates. The ring
 * holds one second of all four, not track 0 six times. */
static void every_audio_track_is_counted(void **state)
{
	(void)state;
	const long audio[] = {320, 160, 96};
	size_t capacity = ring_capacity(6000, audio, 3);
	size_t expected = (size_t)(6000 + 320 + 160 + 96) * 128;
	if (capacity != expected) {
		fprintf(stderr,
			"video 6000 + audio 320/160/96 kbps: ring is %zu bytes, expected %zu "
			"(track 0 counted six times is %zu)\n",
			capacity, expected, (size_t)(6000 + 6 * 320) * 128);
		fail();
	}
}

/* One audio track, the common case: counted once. */
static void single_audio_track_is_counted_once(void **state)
{
	(void)state;
	const long audio[] = {160};
	assert_int_equal(ring_capacity(6000, audio, 1), (6000 + 160) * 128);
}

/* All six tracks in use, each counted once. */
static void six_audio_tracks_are_each_counted(void **state)
{
	(void)state;
	const long audio[MAX_OUTPUT_AUDIO_ENCODERS] = {320, 256, 192, 160, 128, 96};
	long total = 6000;
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		total += audio[i];
	assert_int_equal(ring_capacity(6000, audio, MAX_OUTPUT_AUDIO_ENCODERS), (size_t)total * 128);
}

/* A small total still gets the 128 KiB floor. */
static void small_total_keeps_the_floor(void **state)
{
	(void)state;
	const long audio[] = {64, 32};
	assert_int_equal(ring_capacity(500, audio, 2), 131072);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(every_audio_track_is_counted),
		cmocka_unit_test(single_audio_track_is_counted_once),
		cmocka_unit_test(six_audio_tracks_are_each_counted),
		cmocka_unit_test(small_total_keeps_the_floor),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
