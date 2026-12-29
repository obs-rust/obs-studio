#pragma once

#include <cstdint>

/* The timestamps of the AMD encoder, without AMF or Windows types, so that a
 * test can use them on every platform.
 *
 * libobs counts time in units of 1/fps_num seconds: one frame is fps_den units,
 * 1 at 60 fps and 1001 at 59.94 fps. */

namespace obs_amf {

/* AMF_SECOND: AMF counts in units of 100 ns. */
constexpr int64_t TICKS_PER_SECOND = 10000000;

/* AMF gives the value back unchanged, and only the order counts for it: a frame
 * is one second long here. */
constexpr int64_t to_amf_ts(int64_t ts, int64_t fps_den)
{
	return ts * TICKS_PER_SECOND / fps_den;
}

constexpr int64_t to_obs_ts(int64_t ts, int64_t fps_den)
{
	return ts * fps_den / TICKS_PER_SECOND;
}

/* The DTS of an output packet. AMF gives out the times in the order of the
 * input. With B-frames a packet comes before frames that are shown earlier, so
 * its DTS is `delay_frames` earlier. */
constexpr int64_t packet_dts(int64_t amf_ts, int64_t delay_frames, int64_t fps_den)
{
	return to_obs_ts(amf_ts, fps_den) - delay_frames * fps_den;
}

} // namespace obs_amf
