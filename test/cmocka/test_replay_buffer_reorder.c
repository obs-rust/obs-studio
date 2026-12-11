#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdlib.h>
#include <string.h>

#include <obs-module.h>
#include <util/bmem.h>

#include "obs-ffmpeg-mux.h"

const char *obs_module_text(const char *lookup)
{
	return lookup;
}

static void reorders_video_and_audio_with_normalized_offsets(void **state)
{
	(void)state;

	struct encoder_packet pkts[6];
	memset(pkts, 0, sizeof(pkts));

	/* Video starts at pts=120 (timebase_den=60 -> video_offset=2_000_000 us). */
	pkts[0] = (struct encoder_packet){
		.type = OBS_ENCODER_VIDEO,
		.pts = 120,
		.dts = 118,
		.dts_usec = 1966666,
		.timebase_den = 60,
		.size = 100,
	};
	/* Audio track 0 starts at dts_usec=2_050_000, dts=96000. */
	pkts[1] = (struct encoder_packet){
		.type = OBS_ENCODER_AUDIO,
		.track_idx = 0,
		.pts = 96000,
		.dts = 96000,
		.dts_usec = 2050000,
		.size = 101,
	};
	/* Audio track 1 starts at dts_usec=2_010_000, dts=48000. */
	pkts[2] = (struct encoder_packet){
		.type = OBS_ENCODER_AUDIO,
		.track_idx = 1,
		.pts = 48000,
		.dts = 48000,
		.dts_usec = 2010000,
		.size = 102,
	};
	/* Second video frame: normalized dts_usec = 1983333 - 2000000 = -16667. */
	pkts[3] = (struct encoder_packet){
		.type = OBS_ENCODER_VIDEO,
		.pts = 121,
		.dts = 119,
		.dts_usec = 1983333,
		.timebase_den = 60,
		.size = 103,
	};
	/* Second audio track 0 frame: normalized dts_usec = 21333. */
	pkts[4] = (struct encoder_packet){
		.type = OBS_ENCODER_AUDIO,
		.track_idx = 0,
		.pts = 97024,
		.dts = 97024,
		.dts_usec = 2071333,
		.size = 104,
	};
	/* Earlier audio track 1 frame (same normalized dts_usec=0 as pkts[1] and pkts[2]). */
	pkts[5] = (struct encoder_packet){
		.type = OBS_ENCODER_AUDIO,
		.track_idx = 1,
		.pts = 49024,
		.dts = 49024,
		.dts_usec = 2031333,
		.size = 105,
	};

	replay_buffer_reorder_packets(pkts, 6);

	/* Normalized dts_usec values:
	 *   pkts[0] (size=100): -33334
	 *   pkts[3] (size=103): -16667
	 *   pkts[1] (size=101): 0
	 *   pkts[2] (size=102): 0   (stable order: after size=101)
	 *   pkts[4] (size=104): 21333
	 *   pkts[5] (size=105): 21333 (stable order: after size=104)
	 */
	const size_t expected_sizes[6] = {100, 103, 101, 102, 104, 105};
	const int64_t expected_dts_usec[6] = {-33334, -16667, 0, 0, 21333, 21333};
	for (size_t i = 0; i < 6; i++) {
		assert_int_equal(pkts[i].size, expected_sizes[i]);
		assert_int_equal(pkts[i].dts_usec, expected_dts_usec[i]);
	}
	assert_int_equal(pkts[0].pts, 0);
	assert_int_equal(pkts[0].dts, -2);
	assert_int_equal(pkts[1].pts, 1);
	assert_int_equal(pkts[1].dts, -1);
	assert_int_equal(pkts[2].dts, 0);
	assert_int_equal(pkts[4].dts, 1024);
}

static void sorts_large_reverse_ordered_replay_buffer_cleanly(void **state)
{
	(void)state;

	const size_t n = 20000;
	struct encoder_packet *pkts = bzalloc(n * sizeof(*pkts));
	assert_non_null(pkts);

	for (size_t i = 0; i < n; i++) {
		pkts[i].type = OBS_ENCODER_AUDIO;
		pkts[i].track_idx = 0;
		pkts[i].dts_usec = (int64_t)(n - i) * 1000LL;
		pkts[i].dts = (int64_t)(n - i);
		pkts[i].pts = (int64_t)(n - i);
		pkts[i].size = i + 1;
	}

	replay_buffer_reorder_packets(pkts, n);

	for (size_t i = 1; i < n; i++)
		assert_true(pkts[i - 1].dts_usec <= pkts[i].dts_usec);

	/* First packet after reverse sort was the last input (size == n). */
	assert_int_equal(pkts[0].size, n);
	assert_int_equal(pkts[n - 1].size, 1);

	bfree(pkts);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(reorders_video_and_audio_with_normalized_offsets),
		cmocka_unit_test(sorts_large_reverse_ordered_replay_buffer_cleanly),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
