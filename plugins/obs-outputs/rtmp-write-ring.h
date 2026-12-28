/* The RTMP write ring buffer (obs-rust/obs-studio#7453).
 *
 * The Windows socket loop used to drain the write buffer by shifting the whole
 * remaining backlog to offset 0 after every send (mbedtls_ssl_write caps a send
 * at one 16 KiB TLS record), so a multi-MiB backlog copied hundreds of KiB per
 * record while write_buf_mutex was held across the send. These helpers are a
 * fixed-capacity ring: enqueue appends (splitting a wrap-around into at most two
 * memcpy), the consumer reads one contiguous slice, and advancing read_pos
 * dequeues in O(1) with 0 bytes shifted. Platform-neutral and free of Winsock
 * and libobs, so Linux Tier 2 pins them
 * (test/cmocka/test_obs_outputs_rtmp_write_ring.c) while the Windows loop is
 * the only caller.
 *
 * The caller holds write_buf_mutex around enqueue and around the slice/advance
 * pair; the send itself runs unlocked between them. read_pos does not advance
 * until the send reports RTMP_SEND_WROTE, and the slice is clamped to the ring
 * end, so a WANT_WRITE retry (#2220) repeats the same pointer and length.
 */

#pragma once

#include <stddef.h>
#include <stdint.h>
#include <string.h>

struct rtmp_write_ring {
	uint8_t *buf;
	size_t capacity;
	size_t read_pos;
	size_t write_pos;
	size_t len;
};

/* Empty the ring: read_pos and write_pos return to 0 and len to 0. */
static inline void rtmp_write_ring_reset(struct rtmp_write_ring *ring)
{
	ring->read_pos = 0;
	ring->write_pos = 0;
	ring->len = 0;
}

/* Free bytes in the ring: capacity minus len. */
static inline size_t rtmp_write_ring_free(const struct rtmp_write_ring *ring)
{
	return ring->capacity - ring->len;
}

/* Append `size` bytes from `data`, splitting a wrap-around into at most two
 * memcpy. The caller has checked rtmp_write_ring_free() >= size under the
 * mutex. Returns the number of bytes copied. */
static inline size_t rtmp_write_ring_enqueue(struct rtmp_write_ring *ring, const uint8_t *data, size_t size)
{
	const size_t head = ring->capacity - ring->write_pos;
	const size_t first = size < head ? size : head;
	memcpy(ring->buf + ring->write_pos, data, first);
	if (first != size) {
		memcpy(ring->buf, data + first, size - first);
	}
	ring->write_pos = ring->write_pos + size >= ring->capacity ? ring->write_pos + size - ring->capacity
								   : ring->write_pos + size;
	ring->len += size;
	return size;
}

/* Contiguous readable slice of up to `size` bytes at read_pos, clamped to the
 * ring end so the slice never wraps. *len receives the slice length. */
static inline const uint8_t *rtmp_write_ring_slice(const struct rtmp_write_ring *ring, size_t size, size_t *len)
{
	const size_t to_end = ring->capacity - ring->read_pos;
	const size_t readable = ring->len < size ? ring->len : size;
	*len = readable < to_end ? readable : to_end;
	return *len ? ring->buf + ring->read_pos : NULL;
}

/* Dequeue the `written` bytes the consumer sent: advance read_pos and shrink
 * len. Called only after the send reported RTMP_SEND_WROTE. */
static inline void rtmp_write_ring_advance(struct rtmp_write_ring *ring, size_t written)
{
	ring->read_pos += written;
	if (ring->read_pos >= ring->capacity) {
		ring->read_pos -= ring->capacity;
	}
	ring->len -= written;
}
