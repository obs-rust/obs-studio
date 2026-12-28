/* Regression test for #8028: the replay buffer hung its encoder thread for
 * good when one new packet was past the limit on its own.
 *
 * replay_buffer_purge() in obs-ffmpeg-mux.c dropped the oldest group of
 * packets while the buffer and the new packet were over max_size, or while
 * the new packet was more than max_time after the oldest buffered packet.
 * Once the last buffered packet was gone, cur_size and cur_time were 0, so a
 * packet larger than max_size, or with a dts_usec past max_time, kept the
 * condition true with nothing left to drop: the loop never ended. A loop that
 * did end could also leave a non-keyframe packet at the front of an empty
 * buffer, so a save started in the middle of a group.
 *
 * The purge now keeps the group a non-keyframe packet belongs to, and lets an
 * incoming keyframe drop everything before it.
 *
 * The test feeds the real replay_buffer output's encoded_packet callback
 * (obs-ffmpeg-mux.c is built into the executable) on a muxer it sets up by
 * hand; no OBS core is needed. Each scenario runs in a child process with a
 * watchdog, so the endless loop is a deterministic failure.
 */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include <signal.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

#include <obs-module.h>
#include <util/bmem.h>
#include <util/deque.h>
#include <util/platform.h>

#include "obs-ffmpeg-mux.h"

extern struct obs_output_info replay_buffer;

const char *obs_module_text(const char *lookup)
{
	return lookup;
}

/* Checks inside a child: a cmocka assertion there would jump back into the
 * runner of the forked copy. */
#define CHECK(cond)                                                                  \
	do {                                                                         \
		if (!(cond)) {                                                       \
			fprintf(stderr, "%s:%d: check failed: %s\n", __FILE__, __LINE__, #cond); \
			_exit(1);                                                    \
		}                                                                    \
	} while (0)

/* A scenario's child gets this long; each finishes in microseconds. */
#define WATCHDOG_SECONDS 10

#define SEC 1000000LL

static void init_stream(struct ffmpeg_muxer *stream)
{
	memset(stream, 0, sizeof(*stream));
	stream->max_time = 1000 * SEC;
	os_atomic_set_bool(&stream->active, true);
}

static void set_limits(struct ffmpeg_muxer *stream, int64_t max_size, int64_t max_time)
{
	stream->max_size = max_size;
	stream->max_time = max_time;
}

static void feed(struct ffmpeg_muxer *stream, bool keyframe, enum obs_encoder_type type, int64_t dts_usec, size_t size)
{
	struct encoder_packet pkt = {0};
	pkt.type = type;
	pkt.keyframe = keyframe;
	pkt.dts_usec = dts_usec;
	pkt.sys_dts_usec = dts_usec;
	pkt.size = size;
	replay_buffer.encoded_packet(stream, &pkt);
}

static void video(struct ffmpeg_muxer *stream, bool keyframe, int64_t dts_usec, size_t size)
{
	feed(stream, keyframe, OBS_ENCODER_VIDEO, dts_usec, size);
}

/* Three groups of one keyframe and two frames, 10 bytes each, one second
 * apart: dts 0, 1, 2 s for the keyframes. Filled without limits; each
 * scenario sets its own afterwards. */
static void fill_three_groups(struct ffmpeg_muxer *stream)
{
	for (int g = 0; g < 3; g++) {
		int64_t t = g * SEC;
		video(stream, true, t, 10);
		video(stream, false, t + SEC / 3, 10);
		video(stream, false, t + 2 * SEC / 3, 10);
	}
	CHECK((stream->keyframes) == (3));
}

static struct encoder_packet front(struct ffmpeg_muxer *stream)
{
	struct encoder_packet pkt;
	deque_peek_front(&stream->packets, &pkt, sizeof(pkt));
	return pkt;
}

static struct encoder_packet back(struct ffmpeg_muxer *stream)
{
	struct encoder_packet pkt;
	deque_peek_back(&stream->packets, &pkt, sizeof(pkt));
	return pkt;
}

static size_t count(struct ffmpeg_muxer *stream)
{
	return stream->packets.size / sizeof(struct encoder_packet);
}

/* The buffer must start with a keyframe, and its bookkeeping must match. */
static void assert_consistent(struct ffmpeg_muxer *stream)
{
	struct encoder_packet pkt;
	int64_t size = 0;
	int keyframes = 0;
	size_t n = count(stream);

	CHECK(n > 0);
	struct encoder_packet first = front(stream);
	CHECK((first.type) == (OBS_ENCODER_VIDEO));
	CHECK(first.keyframe);
	CHECK(stream->cur_time == first.dts_usec);

	for (size_t i = 0; i < n; i++) {
		deque_peek_front(&stream->packets, &pkt, sizeof(pkt));
		deque_pop_front(&stream->packets, NULL, sizeof(pkt));
		size += (int64_t)pkt.size;
		if (pkt.type == OBS_ENCODER_VIDEO && pkt.keyframe)
			keyframes++;
		deque_push_back(&stream->packets, &pkt, sizeof(pkt));
	}
	CHECK(stream->cur_size == size);
	CHECK((stream->keyframes) == (keyframes));
}

static void free_stream(struct ffmpeg_muxer *stream)
{
	deque_free(&stream->packets);
}

/* ------------------------------------------------------------------------- */
/* scenarios, each run in its own child */

/* A frame larger than max_size on its own. */
static void oversized_frame(void)
{
	struct ffmpeg_muxer stream;
	init_stream(&stream);
	fill_three_groups(&stream);
	set_limits(&stream, 100, 1000 * SEC);

	video(&stream, false, 2 * SEC + 900000, 500);

	/* The frame needs the newest group, which stays. */
	assert_consistent(&stream);
	CHECK((stream.keyframes) == (1));
	CHECK(front(&stream).dts_usec == 2 * SEC);
	CHECK(back(&stream).size == 500);
	CHECK((count(&stream)) == (4));
	free_stream(&stream);
}

/* A keyframe larger than max_size on its own starts a fresh buffer. */
static void oversized_keyframe(void)
{
	struct ffmpeg_muxer stream;
	init_stream(&stream);
	fill_three_groups(&stream);
	set_limits(&stream, 100, 1000 * SEC);

	video(&stream, true, 3 * SEC, 500);

	assert_consistent(&stream);
	CHECK((stream.keyframes) == (1));
	CHECK((count(&stream)) == (1));
	CHECK(front(&stream).size == 500);
	free_stream(&stream);
}

/* max_time 0, from a script or an edited profile: the first frame after the
 * third keyframe. */
static void zero_max_time(void)
{
	struct ffmpeg_muxer stream;
	init_stream(&stream);
	fill_three_groups(&stream);
	set_limits(&stream, 0, 0);

	video(&stream, false, 2 * SEC + 900000, 10);

	assert_consistent(&stream);
	CHECK((stream.keyframes) == (1));
	CHECK(front(&stream).dts_usec == 2 * SEC);
	free_stream(&stream);
}

/* A frame more than max_time after the newest keyframe, and past max_time
 * itself (a jump in the encoder's timestamps). */
static void time_jump_frame(void)
{
	struct ffmpeg_muxer stream;
	init_stream(&stream);
	fill_three_groups(&stream);
	set_limits(&stream, 0, 5 * SEC);

	video(&stream, false, 100 * SEC, 10);

	assert_consistent(&stream);
	CHECK((stream.keyframes) == (1));
	CHECK(front(&stream).dts_usec == 2 * SEC);
	free_stream(&stream);
}

/* The same jump on a keyframe drops everything before it. */
static void time_jump_keyframe(void)
{
	struct ffmpeg_muxer stream;
	init_stream(&stream);
	fill_three_groups(&stream);
	set_limits(&stream, 0, 5 * SEC);

	video(&stream, true, 100 * SEC, 10);

	assert_consistent(&stream);
	CHECK((count(&stream)) == (1));
	CHECK(front(&stream).dts_usec == 100 * SEC);
	free_stream(&stream);
}

/* The newest group and the frame do not fit together, but the frame alone
 * does: the buffer used to be emptied and start with that frame, which a
 * save cannot decode. */
static void frame_fits_alone(void)
{
	struct ffmpeg_muxer stream;
	init_stream(&stream);
	fill_three_groups(&stream);
	set_limits(&stream, 100, 1000 * SEC);

	video(&stream, false, 2 * SEC + 900000, 80);

	assert_consistent(&stream);
	CHECK((stream.keyframes) == (1));
	CHECK(front(&stream).dts_usec == 2 * SEC);
	CHECK((count(&stream)) == (4));
	free_stream(&stream);
}

/* Audio past the limit on its own keeps the newest group as well. */
static void oversized_audio(void)
{
	struct ffmpeg_muxer stream;
	init_stream(&stream);
	fill_three_groups(&stream);
	set_limits(&stream, 100, 1000 * SEC);

	feed(&stream, false, OBS_ENCODER_AUDIO, 2 * SEC + 900000, 500);

	assert_consistent(&stream);
	CHECK((stream.keyframes) == (1));
	free_stream(&stream);
}

/* Within the limits, only the oldest groups go, as before. */
static void within_limits(void)
{
	struct ffmpeg_muxer stream;
	init_stream(&stream);
	fill_three_groups(&stream);
	set_limits(&stream, 0, 2 * SEC);

	/* 3.0 s - 0 s > 2 s: the first group goes, 3.0 - 1.0 is not > 2. */
	video(&stream, true, 3 * SEC, 10);

	assert_consistent(&stream);
	CHECK((stream.keyframes) == (3));
	CHECK(front(&stream).dts_usec == 1 * SEC);
	CHECK((count(&stream)) == (7));
	free_stream(&stream);

	init_stream(&stream);
	fill_three_groups(&stream);
	set_limits(&stream, 65, 1000 * SEC);
	/* 90 + 10 > 65: one group goes, 60 + 10 > 65: a second. */
	video(&stream, true, 3 * SEC, 10);
	assert_consistent(&stream);
	CHECK((stream.keyframes) == (2));
	CHECK(front(&stream).dts_usec == 2 * SEC);
	free_stream(&stream);
}

/* ------------------------------------------------------------------------- */

static void run_in_child(void (*scenario)(void), const char *name)
{
	fflush(NULL);
	pid_t pid = fork();
	assert_true(pid >= 0);
	if (pid == 0) {
		alarm(WATCHDOG_SECONDS);
		scenario();
		_exit(0);
	}

	int status = 0;
	assert_int_equal(waitpid(pid, &status, 0), pid);
	if (WIFSIGNALED(status) && WTERMSIG(status) == SIGALRM) {
		fprintf(stderr, "%s: replay_buffer_purge() did not return within %d s\n", name, WATCHDOG_SECONDS);
		fail();
	}
	if (!WIFEXITED(status) || WEXITSTATUS(status) != 0) {
		fprintf(stderr, "%s: the child failed (status 0x%x)\n", name, status);
		fail();
	}
}

#define SCENARIO(fn)                          \
	static void test_##fn(void **state)   \
	{                                     \
		(void)state;                  \
		run_in_child(fn, #fn);        \
	}

SCENARIO(oversized_frame)
SCENARIO(oversized_keyframe)
SCENARIO(zero_max_time)
SCENARIO(time_jump_frame)
SCENARIO(time_jump_keyframe)
SCENARIO(frame_fits_alone)
SCENARIO(oversized_audio)
SCENARIO(within_limits)

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_oversized_frame),    cmocka_unit_test(test_oversized_keyframe),
		cmocka_unit_test(test_zero_max_time),      cmocka_unit_test(test_time_jump_frame),
		cmocka_unit_test(test_time_jump_keyframe), cmocka_unit_test(test_frame_fits_alone),
		cmocka_unit_test(test_oversized_audio),    cmocka_unit_test(test_within_limits),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
