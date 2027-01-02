// C++ headers go before cmocka.h because cmocka.h defines macros that clash
// with standard library headers and needs stdint.h first on macOS.
#include "whip-stop.h"

#include <atomic>
#include <thread>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

/* When a WHIP stream ends (obs-rust/obs-studio#8310).
 *
 * The output closed the connection as soon as it was stopped, so the frames
 * that the encoder still held were missing, about 0.8 s of each stream. They
 * belong to the stream up to the stop time that libobs gives the output. */

namespace {

constexpr int64_t FIRST_USEC = 5000000;

int64_t frame_usec(int frame)
{
	return FIRST_USEC + (int64_t)frame * 1000000 / 30;
}

/* The stop time of libobs is in nanoseconds. */
uint64_t stop_time(int frame)
{
	return (uint64_t)frame_usec(frame) * 1000;
}

struct encoder_packet make_packet(enum obs_encoder_type type, int frame, size_t track = 0)
{
	struct encoder_packet packet = {};
	packet.type = type;
	packet.track_idx = track;
	packet.pts = packet.dts = frame;
	packet.timebase_num = 1;
	packet.timebase_den = 30;
	packet.sys_dts_usec = frame_usec(frame);
	return packet;
}

WHIPStopAction video(WHIPStop &stop, int frame, size_t track = 0)
{
	return stop.Packet(make_packet(OBS_ENCODER_VIDEO, frame, track));
}

WHIPStopAction audio(WHIPStop &stop, int frame)
{
	return stop.Packet(make_packet(OBS_ENCODER_AUDIO, frame));
}

/* The encoder is 30 frames behind when the stop comes. */
void packets_before_the_stop_time_are_sent(void **)
{
	WHIPStop stop;
	stop.Begin();
	for (int i = 0; i < 60; i++) {
		assert_true(video(stop, i) == WHIPStopAction::Send);
	}

	assert_true(stop.Request(stop_time(90)));
	for (int i = 60; i < 90; i++) {
		assert_true(video(stop, i) == WHIPStopAction::Send);
		assert_true(audio(stop, i) == WHIPStopAction::Send);
	}
	assert_true(audio(stop, 90) == WHIPStopAction::Skip);
	assert_true(video(stop, 90) == WHIPStopAction::End);
	assert_true(video(stop, 91) == WHIPStopAction::Skip);
	assert_true(audio(stop, 91) == WHIPStopAction::Skip);
}

/* whip_output_audio has no video that could end it. */
void audio_alone_ends_too(void **)
{
	WHIPStop stop;
	stop.Begin();
	assert_true(audio(stop, 0) == WHIPStopAction::Send);
	assert_true(stop.Request(stop_time(10)));
	assert_true(audio(stop, 9) == WHIPStopAction::Send);
	assert_true(audio(stop, 10) == WHIPStopAction::End);
	assert_true(audio(stop, 11) == WHIPStopAction::Skip);
}

/* A second stop does not move the end. */
void second_stop_changes_nothing(void **)
{
	WHIPStop stop;
	stop.Begin();
	assert_true(video(stop, 0) == WHIPStopAction::Send);
	assert_true(stop.Request(stop_time(10)));
	assert_true(stop.Request(stop_time(5)));
	assert_true(video(stop, 9) == WHIPStopAction::Send);
	assert_true(video(stop, 10) == WHIPStopAction::End);
}

/* No packet will come that could end the stream: the caller has to stop it. */
void nothing_to_wait_for(void **)
{
	WHIPStop stop;
	assert_false(stop.Request(stop_time(10))); /* connecting */

	stop.Begin();
	assert_false(stop.Request(0)); /* a forced stop */

	assert_false(stop.Cancel());               /* the connection broke */
	assert_false(stop.Request(stop_time(10))); /* waiting to reconnect */
	assert_true(video(stop, 1) == WHIPStopAction::Skip);

	stop.Begin();
	assert_true(stop.Request(stop_time(10)));
	assert_true(video(stop, 10) == WHIPStopAction::End);
	assert_false(stop.Request(stop_time(20))); /* already over */
}

/* A connection that breaks while the output stops is no reason to reconnect,
 * so Cancel() tells that a stop was wanted. */
void break_during_a_stop(void **)
{
	WHIPStop stop;
	stop.Begin();
	assert_true(stop.Request(stop_time(10)));
	assert_true(stop.Cancel());
	assert_false(stop.Cancel());

	stop.Begin(); /* and the next stream knows nothing of it */
	assert_true(video(stop, 50) == WHIPStopAction::Send);
	assert_false(stop.Cancel());
}

/* The packets, the user and the connection are on different threads. The
 * stream ends once: by a packet, or by Cancel(). */
void ends_once(void **)
{
	for (int run = 0; run < 200; run++) {
		WHIPStop stop;
		stop.Begin();
		std::atomic<int> ends{0};
		std::thread packets([&] {
			for (int i = 0; i < 200; i++) {
				if (video(stop, i) == WHIPStopAction::End) {
					ends++;
				}
			}
		});
		std::thread user([&] { stop.Request(stop_time(run)); });
		std::thread connection([&] {
			if (stop.Cancel()) {
				ends++;
			}
		});
		packets.join();
		user.join();
		connection.join();
		assert_true(ends <= 1);
	}
}

} // namespace

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(packets_before_the_stop_time_are_sent),
		cmocka_unit_test(audio_alone_ends_too),
		cmocka_unit_test(second_stop_changes_nothing),
		cmocka_unit_test(nothing_to_wait_for),
		cmocka_unit_test(break_during_a_stop),
		cmocka_unit_test(ends_once),
	};
	return cmocka_run_group_tests(tests, nullptr, nullptr);
}
