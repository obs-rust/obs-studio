/* The DTS of the AMD encoder at frame rates like 59.94
 * (obs-rust/obs-studio#8164).
 *
 * libobs counts time in units of 1/fps_num seconds, so one frame is 1001 units
 * at 60000/1001 fps, and 1 at 60. The encoder takes the delay of its B-frames
 * off the DTS. It took 3 units instead of 3 frames, so at 59.94 fps most
 * packets had a DTS after their PTS. FFmpeg refuses these packets, and
 * obs-ffmpeg-mux ignores that: the recording lost most of its frames.
 *
 * AMF gives the times out in the order of the input, and each packet carries
 * the PTS of its own frame. The test does the same for groups of B-frames. */

#include <cstdint>
#include <cstdio>
#include <vector>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

#include "amf-timestamps.hpp"

namespace {

struct Rate {
	int64_t num, den;
};

constexpr Rate RATES[] = {{60, 1}, {30, 1}, {60000, 1001}, {30000, 1001}, {24000, 1001}, {120000, 1001}};
constexpr int64_t FRAMES = 121;

/* The frames in the order of the packets: every frame that others refer to
 * comes before the B-frames that are shown before it. */
std::vector<int64_t> packet_order(int64_t b_frames)
{
	std::vector<int64_t> order{0};
	for (int64_t first = 1; first < FRAMES; first += b_frames + 1) {
		const int64_t last = first + b_frames < FRAMES ? first + b_frames : FRAMES - 1;
		order.push_back(last);
		for (int64_t frame = first; frame < last; frame++) {
			order.push_back(frame);
		}
	}
	return order;
}

void check_dts(const Rate &rate, int64_t b_frames)
{
	const std::vector<int64_t> order = packet_order(b_frames);
	assert_int_equal(order.size(), FRAMES);
	const int64_t delay = b_frames ? b_frames + 1 : 0; /* as amf_avc_create() sets it */

	int64_t late = 0;
	int64_t last_dts = INT64_MIN;
	for (size_t i = 0; i < order.size(); i++) {
		const int64_t input_ts = static_cast<int64_t>(i) * rate.den;
		const int64_t pts = order[i] * rate.den;
		const int64_t dts = obs_amf::packet_dts(obs_amf::to_amf_ts(input_ts, rate.den), delay, rate.den);
		late += dts > pts;
		assert_true(dts > last_dts);
		last_dts = dts;
	}
	if (late) {
		std::fprintf(stderr, "%d/%d fps, %d B-frames: %d of %d packets have a DTS after their PTS\n",
			     static_cast<int>(rate.num), static_cast<int>(rate.den), static_cast<int>(b_frames),
			     static_cast<int>(late), static_cast<int>(FRAMES));
	}
	assert_int_equal(late, 0);
}

void whole_frame_rates(void **)
{
	for (const Rate &rate : RATES) {
		for (int64_t b_frames = 0; rate.den == 1 && b_frames <= 5; b_frames++) {
			check_dts(rate, b_frames);
		}
	}
}

void ntsc_frame_rates_without_b_frames(void **)
{
	for (const Rate &rate : RATES) {
		check_dts(rate, 0);
	}
}

void ntsc_frame_rates_with_b_frames(void **)
{
	for (const Rate &rate : RATES) {
		for (int64_t b_frames = 1; b_frames <= 5; b_frames++) {
			check_dts(rate, b_frames);
		}
	}
}

/* An encoder that takes every second frame: a frame is 2 units at 60 fps. */
void every_second_frame(void **)
{
	check_dts({60, 2}, 2);
	check_dts({60000, 2002}, 2);
}

/* AMF gets a time and gives it back: nothing is lost on the way, also after a
 * day. */
void times_come_back_exactly(void **)
{
	for (const Rate &rate : RATES) {
		const int64_t day = 86400 * rate.num / rate.den;
		for (int64_t frame : {int64_t{0}, int64_t{1}, int64_t{2}, int64_t{12345}, day, day + 1}) {
			const int64_t ts = frame * rate.den;
			assert_int_equal(obs_amf::to_obs_ts(obs_amf::to_amf_ts(ts, rate.den), rate.den), ts);
		}
	}
}

} // namespace

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(whole_frame_rates),
		cmocka_unit_test(ntsc_frame_rates_without_b_frames),
		cmocka_unit_test(ntsc_frame_rates_with_b_frames),
		cmocka_unit_test(every_second_frame),
		cmocka_unit_test(times_come_back_exactly),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
