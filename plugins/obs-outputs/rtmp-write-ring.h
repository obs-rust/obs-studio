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
 *
 * RED: the helpers below are stubs; the GREEN commit implements them and wires
 * them into struct rtmp_stream.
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
	(void)ring;
}

/* Free bytes in the ring: capacity minus len. */
static inline size_t rtmp_write_ring_free(const struct rtmp_write_ring *ring)
{
	(void)ring;
	return 0;
}

/* Append `size` bytes from `data`, splitting a wrap-around into at most two
 * memcpy. The caller has checked rtmp_write_ring_free() >= size under the
 * mutex. Returns the number of bytes copied. */
static inline size_t rtmp_write_ring_enqueue(struct rtmp_write_ring *ring, const uint8_t *data, size_t size)
{
	(void)ring;
	(void)data;
	(void)size;
	return 0;
}

/* Contiguous readable slice of up to `size` bytes at read_pos, clamped to the
 * ring end so the slice never wraps. *len receives the slice length. */
static inline const uint8_t *rtmp_write_ring_slice(const struct rtmp_write_ring *ring, size_t size, size_t *len)
{
	(void)ring;
	(void)size;
	*len = 0;
	return NULL;
}

/* Dequeue the `written` bytes the consumer sent: advance read_pos and shrink
 * len. Called only after the send reported RTMP_SEND_WROTE. */
static inline void rtmp_write_ring_advance(struct rtmp_write_ring *ring, size_t written)
{
	(void)ring;
	(void)written;
}