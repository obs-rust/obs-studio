/* The RTMP write ring buffer helpers (obs-rust/obs-studio#7453).
 *
 * Standalone: plugins/obs-outputs/rtmp-write-ring.h is pure logic with no
 * libobs or Winsock dependency, so this test links only cmocka and runs on
 * every host (Linux Tier 2 pins it while the Windows socket loop is the only
 * caller). The cases pin the contract the GREEN commit implements:
 * enqueue splits a wrap-around into at most two memcpy, the consumer slice is
 * contiguous and clamped to the ring end, advance dequeues in O(1) with 0
 * bytes shifted, and a WANT_WRITE retry (#2220) repeats the same pointer and
 * length. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
#include <rtmp-write-ring.h>

#include <stdlib.h>

#define RING_SMALL 64
#define RING_PROD 131072 /* production floor: max(total_bitrate * 128, 131072) */
#define DRAIN_CHUNK 16384 /* TLS record cap; the socket loop drains one at a time */

static void fill_pattern(uint8_t *buf, size_t size, uint8_t seed)
{
	for (size_t i = 0; i < size; i++) {
		buf[i] = (uint8_t)(seed + i);
	}
}

static void test_ring_enqueue_slice_advance_basic(void **state)
{
	(void)state;
	uint8_t *buf = malloc(RING_SMALL);
	assert_non_null(buf);
	struct rtmp_write_ring ring = {.buf = buf, .capacity = RING_SMALL};

	static const char text[] = "hello world";
	size_t copied = rtmp_write_ring_enqueue(&ring, (const uint8_t *)text, sizeof(text) - 1);
	assert_int_equal(copied, 11);
	assert_int_equal(ring.len, 11);
	assert_int_equal(rtmp_write_ring_free(&ring), RING_SMALL - 11);

	size_t len = 99;
	const uint8_t *slice = rtmp_write_ring_slice(&ring, 16, &len);
	assert_non_null(slice);
	assert_int_equal(len, 11);
	assert_memory_equal(slice, text, 11);

	rtmp_write_ring_advance(&ring, 11);
	assert_int_equal(ring.len, 0);
	assert_int_equal(ring.read_pos, 11);
	assert_int_equal(rtmp_write_ring_free(&ring), RING_SMALL);

	len = 99;
	assert_null(rtmp_write_ring_slice(&ring, 16, &len));
	assert_int_equal(len, 0);
	free(buf);
}

static void test_ring_wraparound_slice_never_wraps(void **state)
{
	(void)state;
	uint8_t *buf = malloc(RING_SMALL);
	assert_non_null(buf);
	struct rtmp_write_ring ring = {.buf = buf, .capacity = RING_SMALL};

	uint8_t first[48];
	uint8_t second[32];
	fill_pattern(first, sizeof(first), 1);
	fill_pattern(second, sizeof(second), 100);

	/* Fill to the end, drain, then enqueue past the end: the second write
	 * wraps and must land as two contiguous runs. */
	assert_int_equal(rtmp_write_ring_enqueue(&ring, first, sizeof(first)), 48);
	rtmp_write_ring_advance(&ring, 48);
	assert_int_equal(rtmp_write_ring_enqueue(&ring, second, sizeof(second)), 32);
	assert_int_equal(ring.write_pos, (48 + 32) % RING_SMALL);
	assert_int_equal(ring.len, 32);

	/* read_pos sits at 48 with 32 readable bytes, so only the 16 bytes up to
	 * the ring end are contiguous; the slice must clamp, never wrap. */
	size_t len = 99;
	const uint8_t *slice = rtmp_write_ring_slice(&ring, 64, &len);
	assert_non_null(slice);
	assert_int_equal(len, 16);
	assert_ptr_equal(slice, buf + 48);
	assert_memory_equal(slice, second, 16);

	rtmp_write_ring_advance(&ring, 16);
	assert_int_equal(ring.read_pos, 0);
	assert_int_equal(ring.len, 16);

	len = 99;
	slice = rtmp_write_ring_slice(&ring, 64, &len);
	assert_non_null(slice);
	assert_int_equal(len, 16);
	assert_ptr_equal(slice, buf);
	assert_memory_equal(slice, second + 16, 16);

	rtmp_write_ring_advance(&ring, 16);
	assert_int_equal(ring.len, 0);
	free(buf);
}

static void test_ring_retry_repeats_same_pointer_and_length(void **state)
{
	(void)state;
	uint8_t *buf = malloc(RING_SMALL);
	assert_non_null(buf);
	struct rtmp_write_ring ring = {.buf = buf, .capacity = RING_SMALL};

	uint8_t first[48];
	uint8_t second[32];
	fill_pattern(first, sizeof(first), 7);
	fill_pattern(second, sizeof(second), 200);
	/* Drive read_pos to 48 with 32 readable bytes so the window straddles
	 * the ring end: 16 contiguous bytes, then the wrapped remainder. */
	assert_int_equal(rtmp_write_ring_enqueue(&ring, first, sizeof(first)), 48);
	rtmp_write_ring_advance(&ring, 48);
	assert_int_equal(rtmp_write_ring_enqueue(&ring, second, sizeof(second)), 32);
	assert_int_equal(ring.len, 32);
	assert_int_equal(ring.read_pos, 48);

	size_t len = 99;
	const uint8_t *slice = rtmp_write_ring_slice(&ring, 64, &len);
	assert_non_null(slice);
	assert_int_equal(len, 16);
	assert_ptr_equal(slice, buf + 48);
	assert_memory_equal(slice, second, 16);
	const uint8_t *first_pointer = slice;

	/* WANT_WRITE: nothing was accepted, advance(0), the retry must repeat the
	 * same pointer and length (obs-rust/obs-studio#2220). */
	rtmp_write_ring_advance(&ring, 0);
	len = 99;
	slice = rtmp_write_ring_slice(&ring, 64, &len);
	assert_non_null(slice);
	assert_ptr_equal(slice, first_pointer);
	assert_int_equal(len, 16);

	/* Partial send: advance by what was written, the next slice continues. */
	rtmp_write_ring_advance(&ring, 6);
	len = 99;
	slice = rtmp_write_ring_slice(&ring, 64, &len);
	assert_non_null(slice);
	assert_int_equal(len, 10);
	assert_ptr_equal(slice, first_pointer + 6);
	assert_memory_equal(slice, second + 6, 10);
	free(buf);
}

static void test_ring_reset_clears_positions(void **state)
{
	(void)state;
	uint8_t *buf = malloc(RING_SMALL);
	assert_non_null(buf);
	struct rtmp_write_ring ring = {.buf = buf, .capacity = RING_SMALL};

	uint8_t data[40];
	fill_pattern(data, sizeof(data), 3);
	rtmp_write_ring_enqueue(&ring, data, 40);
	rtmp_write_ring_advance(&ring, 20);
	rtmp_write_ring_reset(&ring);
	assert_int_equal(ring.len, 0);
	assert_int_equal(ring.read_pos, 0);
	assert_int_equal(ring.write_pos, 0);
	assert_int_equal(rtmp_write_ring_free(&ring), RING_SMALL);

	/* A fatal shutdown resets under the mutex; the ring must accept fresh
	 * data from offset 0 afterwards. */
	assert_int_equal(rtmp_write_ring_enqueue(&ring, data, 40), 40);
	size_t len = 99;
	const uint8_t *slice = rtmp_write_ring_slice(&ring, 64, &len);
	assert_non_null(slice);
	assert_int_equal(len, 40);
	assert_memory_equal(slice, data, 40);
	free(buf);
}

static void test_ring_1mib_enqueue_16kib_drain_fidelity(void **state)
{
	(void)state;
	uint8_t *buf = malloc(RING_PROD);
	uint8_t *expected = malloc(1024 * 1024);
	assert_non_null(buf);
	assert_non_null(expected);
	fill_pattern(expected, 1024 * 1024, 0x5A);

	struct rtmp_write_ring ring = {.buf = buf, .capacity = RING_PROD};
	size_t produced = 0;
	size_t consumed = 0;

	/* Producer: 1 MiB in 16 KiB chunks; drain a chunk whenever the ring is
	 * full (the congestion check in production rejects instead, but the
	 * helper contract is enqueue-after-free-check). */
	while (produced < 1024 * 1024) {
		while (rtmp_write_ring_free(&ring) < DRAIN_CHUNK) {
			size_t len = 99;
			const uint8_t *slice = rtmp_write_ring_slice(&ring, DRAIN_CHUNK, &len);
			assert_non_null(slice);
			assert_int_equal(len, DRAIN_CHUNK);
			assert_memory_equal(slice, expected + consumed, len);
			rtmp_write_ring_advance(&ring, len);
			consumed += len;
		}
		size_t chunk = 1024 * 1024 - produced;
		if (chunk > DRAIN_CHUNK) {
			chunk = DRAIN_CHUNK;
		}
		assert_int_equal(rtmp_write_ring_enqueue(&ring, expected + produced, chunk), chunk);
		produced += chunk;
	}

	/* Drain the tail and verify byte-for-byte fidelity across every wrap. */
	while (ring.len > 0) {
		size_t len = 99;
		const uint8_t *slice = rtmp_write_ring_slice(&ring, DRAIN_CHUNK, &len);
		assert_non_null(slice);
		assert_memory_equal(slice, expected + consumed, len);
		rtmp_write_ring_advance(&ring, len);
		consumed += len;
	}
	assert_int_equal(consumed, 1024 * 1024);
	assert_int_equal(ring.len, 0);
	free(buf);
	free(expected);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_ring_enqueue_slice_advance_basic),
		cmocka_unit_test(test_ring_wraparound_slice_never_wraps),
		cmocka_unit_test(test_ring_retry_repeats_same_pointer_and_length),
		cmocka_unit_test(test_ring_reset_clears_positions),
		cmocka_unit_test(test_ring_1mib_enqueue_16kib_drain_fidelity),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
