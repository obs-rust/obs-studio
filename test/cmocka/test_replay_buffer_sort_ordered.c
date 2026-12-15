/* Replay Buffer save, ordered snapshots (#6672). The buffer appends packets
 * in arrival order and replay_buffer_sort_packets() orders the snapshot on
 * the mux thread (#6574): ascending dts_usec, equal timestamps in reverse
 * arrival order, the order the old insertion sort gave.
 *
 * Interleaved encoder output is almost always in order already. Such a
 * snapshot is put in order without the merge sort's scratch copy of every
 * packet: nothing is allocated, and each run of equal timestamps is reversed
 * in place. Any snapshot that is not in order, even by one packet after a
 * run of equal timestamps, still goes through the merge sort and gives the
 * insertion order.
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

/* Sorts got and checks it against the insertion order of the same packets,
 * by timestamp and arrival index (pts). Returns the allocations it made. */
static long sort_and_compare(mux_packets_t *got)
{
	mux_packets_t want = {0};
	for (size_t i = 0; i < got->num; i++)
		reference_insert(&want, &got->array[i]);

	long before = bnum_allocs();
	replay_buffer_sort_packets(got);
	long allocs = bnum_allocs() - before;

	assert_int_equal(got->num, want.num);
	for (size_t i = 0; i < got->num; i++) {
		assert_true(got->array[i].dts_usec == want.array[i].dts_usec);
		assert_true(got->array[i].pts == want.array[i].pts);
	}
	da_free(want);
	return allocs;
}

static void push(mux_packets_t *packets, int64_t dts_usec, enum obs_encoder_type type)
{
	struct encoder_packet pkt = {0};
	pkt.dts_usec = dts_usec;
	pkt.pts = (int64_t)packets->num; /* arrival index */
	pkt.type = type;
	da_push_back(*packets, &pkt);
}

/* What a buffer holds: one 60 fps video track and six 48 kHz audio tracks of
 * 1024 samples per packet, interleaved by ascending integer microseconds,
 * video first where a video and an audio packet share a timestamp, and all
 * six audio tracks sharing each audio timestamp. */
static void fill_interleaved(mux_packets_t *packets, size_t seconds)
{
	const int64_t end = (int64_t)seconds * 1000000;
	int64_t frame = 0, audio = 0;
	for (;;) {
		int64_t v = frame * 1000000 / 60;
		int64_t a = audio * 1024 * 1000000 / 48000;
		if (v >= end && a >= end)
			break;
		if (v <= a && v < end) {
			push(packets, v, OBS_ENCODER_VIDEO);
			frame++;
		} else {
			for (int track = 0; track < 6; track++)
				push(packets, a, OBS_ENCODER_AUDIO);
			audio++;
		}
	}
}

static void an_interleaved_buffer_sorts_without_allocating(void **state)
{
	(void)state;
	mux_packets_t got = {0};
	fill_interleaved(&got, 10);
	/* 600 frames and 469 audio packets on each of six tracks. */
	assert_int_equal(got.num, 600 + 6 * 469);
	assert_int_equal(sort_and_compare(&got), 0);
	da_free(got);
}

static void runs_of_equal_timestamps_are_reversed(void **state)
{
	(void)state;
	static const int64_t dts[] = {0, 0, 0, 1, 2, 2, 3, 3, 3, 3, 4};
	mux_packets_t got = {0};
	for (size_t i = 0; i < sizeof(dts) / sizeof(dts[0]); i++)
		push(&got, dts[i], OBS_ENCODER_AUDIO);
	assert_int_equal(sort_and_compare(&got), 0);
	/* The run 3,3,3,3 arrived as 6..9 and leaves as 9..6. */
	assert_true(got.array[6].pts == 9);
	assert_true(got.array[9].pts == 6);
	da_free(got);

	/* All equal: the whole snapshot reversed. */
	for (int i = 0; i < 5; i++)
		push(&got, 7, OBS_ENCODER_VIDEO);
	assert_int_equal(sort_and_compare(&got), 0);
	assert_true(got.array[0].pts == 4);
	da_free(got);

	/* Strictly ascending: unchanged. */
	for (int i = 0; i < 5; i++)
		push(&got, i, OBS_ENCODER_VIDEO);
	assert_int_equal(sort_and_compare(&got), 0);
	assert_true(got.array[0].pts == 0 && got.array[4].pts == 4);
	da_free(got);
}

static void a_late_inversion_after_a_tie_run_still_sorts(void **state)
{
	(void)state;
	mux_packets_t got = {0};

	/* The last packet steps back below a run of equal timestamps. */
	static const int64_t dts[] = {0, 1, 1, 1, 0};
	for (size_t i = 0; i < sizeof(dts) / sizeof(dts[0]); i++)
		push(&got, dts[i], OBS_ENCODER_AUDIO);
	sort_and_compare(&got);
	da_free(got);

	/* A whole buffer in order but its last packet, moved to 1 us. */
	fill_interleaved(&got, 2);
	got.array[got.num - 1].dts_usec = 1;
	sort_and_compare(&got);
	da_free(got);
}

static void one_packet_out_of_order_anywhere_still_sorts(void **state)
{
	(void)state;
	/* An ordered snapshot of runs of three (0, 2, ..., 14), and each packet
	 * in turn given every timestamp from -1 to 9: before the first run, on
	 * a run, or between two. */
	const size_t n = 24;
	for (size_t at = 0; at < n; at++) {
		for (int64_t to = -1; to <= (int64_t)(n / 3) + 1; to++) {
			mux_packets_t got = {0};
			for (size_t i = 0; i < n; i++)
				push(&got, (int64_t)(i / 3) * 2, OBS_ENCODER_AUDIO);
			got.array[at].dts_usec = to;
			sort_and_compare(&got);
			da_free(got);
		}
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(an_interleaved_buffer_sorts_without_allocating),
		cmocka_unit_test(runs_of_equal_timestamps_are_reversed),
		cmocka_unit_test(a_late_inversion_after_a_tie_run_still_sorts),
		cmocka_unit_test(one_packet_out_of_order_anywhere_still_sorts),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
