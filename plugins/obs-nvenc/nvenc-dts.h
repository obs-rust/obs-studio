#pragma once

#include <stdint.h>
#include <util/deque.h>

/* DTS of the next packet, from the queue of submitted frames' pts. lead starts
 * as the number of B-frames (0 for AV1). The first lead packets count up to the
 * first pts; packet n then takes the pts of frame n - lead, which was submitted
 * no later than the packet's own frame. Subtracting a fixed delay instead would
 * pass the pts of B-frames that come before a gap left by dropped frames. */
static inline int64_t nvenc_next_dts(struct deque *pts_list, int *lead, uint32_t timebase_num)
{
	int64_t dts;
	if (*lead > 0) {
		deque_peek_front(pts_list, &dts, sizeof(dts));
		return dts - (int64_t)(*lead)-- * timebase_num;
	}
	deque_pop_front(pts_list, &dts, sizeof(dts));
	return dts;
}
