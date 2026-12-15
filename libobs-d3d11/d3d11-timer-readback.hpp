/* Non-blocking D3D11 GPU timer query readback (obs-rust/obs-studio#6896).
 * Platform neutral, so the Linux cmocka lane tests it directly
 * (test/cmocka/test_d3d11_timer_readback.cpp). */

#pragma once

#include <cstdint>

namespace obs_d3d11 {

inline constexpr unsigned int kAsyncGetDataDoNotFlush = 0x1; /* D3D11_ASYNC_GETDATA_DONOTFLUSH */
inline constexpr long kHResultOk = 0;                        /* S_OK */
inline constexpr long kHResultFalse = 1;                     /* S_FALSE */

/* RED stub: reproduces the old blocking behavior so test_d3d11_timer_readback fails first. */
template<typename GetBeginFn, typename GetEndFn>
inline bool ReadTimerNonBlocking(GetBeginFn &&get_begin, GetEndFn &&get_end, uint64_t *ticks)
{
	uint64_t begin = 0;
	long hr_begin = get_begin(&begin, sizeof(begin), 0);
	uint64_t end = 0;
	long hr_end = get_end(&end, sizeof(end), 0);
	if (hr_begin >= 0 && hr_end >= 0) {
		*ticks = end - begin;
		return true;
	}
	return false;
}

template<typename DisjointData, typename GetDisjointFn>
inline bool ReadTimerRangeNonBlocking(GetDisjointFn &&get_disjoint, bool *disjoint, uint64_t *frequency)
{
	DisjointData data{};
	long hr = get_disjoint(&data, sizeof(data), 0);
	if (hr >= 0) {
		*disjoint = data.Disjoint != 0;
		*frequency = data.Frequency;
		return true;
	}
	return false;
}

} // namespace obs_d3d11
