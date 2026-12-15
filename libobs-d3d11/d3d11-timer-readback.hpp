/* Non-blocking D3D11 GPU timer query readback (obs-rust/obs-studio#6896).
 * Platform neutral, so the Linux cmocka lane tests it directly
 * (test/cmocka/test_d3d11_timer_readback.cpp). */

#pragma once

#include <cstdint>

namespace obs_d3d11 {

inline constexpr unsigned int kAsyncGetDataDoNotFlush = 0x1; /* D3D11_ASYNC_GETDATA_DONOTFLUSH */
inline constexpr long kHResultOk = 0;                        /* S_OK */
inline constexpr long kHResultFalse = 1;                     /* S_FALSE */

/* Reads begin and end timestamp queries once with D3D11_ASYNC_GETDATA_DONOTFLUSH.
 * Returns false immediately on S_FALSE or any error without spinning. */
template<typename GetBeginFn, typename GetEndFn>
inline bool ReadTimerNonBlocking(GetBeginFn &&get_begin, GetEndFn &&get_end, uint64_t *ticks)
{
	uint64_t begin = 0;
	if (get_begin(&begin, sizeof(begin), kAsyncGetDataDoNotFlush) != kHResultOk) {
		return false;
	}

	uint64_t end = 0;
	if (get_end(&end, sizeof(end), kAsyncGetDataDoNotFlush) != kHResultOk) {
		return false;
	}

	*ticks = end - begin;
	return true;
}

template<typename DisjointData, typename GetDisjointFn>
inline bool ReadTimerRangeNonBlocking(GetDisjointFn &&get_disjoint, bool *disjoint, uint64_t *frequency)
{
	DisjointData data{};
	if (get_disjoint(&data, sizeof(data), kAsyncGetDataDoNotFlush) != kHResultOk) {
		return false;
	}

	*disjoint = data.Disjoint != 0;
	*frequency = data.Frequency;
	return true;
}

} // namespace obs_d3d11
