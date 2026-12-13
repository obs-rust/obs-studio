/* Replay Buffer save (#6574): replay_buffer_save() used to insertion-sort
 * every buffered packet with da_insert() on the encoder thread, O(N^2) for the
 * 100k+ packets of a long buffer, stalling streaming and recording while the
 * replay was saved. The save now takes an O(N) snapshot and the mux thread
 * orders it with replay_buffer_sort_packets(), which must give the same order
 * the insertion sort gave (ascending dts_usec, equal timestamps in reverse
 * arrival order) in O(N log N).
 *
 * obs-ffmpeg-mux.c is built into the test. No display or OBS core is needed.
 */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <string.h>
#include <cmocka.h>

#include <obs-module.h>
#include <util/bmem.h>
#include <util/platform.h>

#include "obs-ffmpeg-mux.h"

const char *obs_module_text(const char *lookup)
{
	return lookup;
}

/* The order the old insertion sort produced. */
static void reference_insert(mux_packets_t *packets, struct encoder_packet *pkt)
{
	size_t idx;
	for (idx = packets->num; idx > 0; idx--) {
		if (packets->array[idx - 1].dts_usec < pkt->dts_usec)
			break;
	}
	da_insert(*packets, idx, pkt);
}

static void matches_insertion_order(void **state)
{
	(void)state;
	mux_packets_t got = {0};
	mux_packets_t want = {0};
	uint32_t seed = 12345;

	for (int64_t i = 0; i < 3000; i++) {
		seed = seed * 1103515245u + 12345u;
		struct encoder_packet pkt = {0};
		/* Interleaved tracks, many equal timestamps. */
		pkt.dts_usec = i / 3 + (int64_t)((seed >> 16) % 7) - 3;
		pkt.pts = i; /* arrival index, identifies the packet */
		pkt.type = (i % 3) ? OBS_ENCODER_AUDIO : OBS_ENCODER_VIDEO;
		da_push_back(got, &pkt);
		reference_insert(&want, &pkt);
	}

	replay_buffer_sort_packets(&got);

	assert_int_equal(got.num, want.num);
	for (size_t i = 0; i < got.num; i++) {
		assert_true(got.array[i].dts_usec == want.array[i].dts_usec);
		assert_true(got.array[i].pts == want.array[i].pts);
	}
	da_free(got);
	da_free(want);
}

static void large_buffer_sorts_quickly(void **state)
{
	(void)state;
	const size_t n = 400000;
	mux_packets_t got = {0};
	da_reserve(got, n);
	/* Worst case for insertion: arrival order is descending. */
	for (size_t i = 0; i < n; i++) {
		struct encoder_packet pkt = {0};
		pkt.dts_usec = (int64_t)(n - i);
		pkt.pts = (int64_t)i;
		da_push_back(got, &pkt);
	}

	uint64_t start = os_gettime_ns();
	replay_buffer_sort_packets(&got);
	uint64_t elapsed_ms = (os_gettime_ns() - start) / 1000000;

	for (size_t i = 0; i < n; i++)
		assert_true(got.array[i].dts_usec == (int64_t)(i + 1));
	/* O(N log N) takes milliseconds; O(N^2) moves ~8e10 structs. */
	assert_true(elapsed_ms < 3000);
	da_free(got);
}

static void empty_and_single(void **state)
{
	(void)state;
	mux_packets_t got = {0};
	replay_buffer_sort_packets(&got);
	assert_int_equal(got.num, 0);
	struct encoder_packet pkt = {.dts_usec = 5, .pts = 9};
	da_push_back(got, &pkt);
	replay_buffer_sort_packets(&got);
	assert_int_equal(got.num, 1);
	assert_true(got.array[0].pts == 9);
	da_free(got);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(matches_insertion_order),
		cmocka_unit_test(large_buffer_sorts_quickly),
		cmocka_unit_test(empty_and_single),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
