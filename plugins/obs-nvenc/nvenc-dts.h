#pragma once

#include <stdint.h>
#include <util/deque.h>

/* DTS of the next packet, from the queue of submitted frames' pts. lead is the
 * number of B-frames (0 for AV1). */
static inline int64_t nvenc_next_dts(struct deque *pts_list, int *lead, uint32_t timebase_num)
{
	int64_t dts;
	deque_pop_front(pts_list, &dts, sizeof(dts));
	return dts - (int64_t)*lead * timebase_num;
}
