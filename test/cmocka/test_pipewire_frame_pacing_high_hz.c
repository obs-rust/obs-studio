#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>

#include <util/c99defs.h>

#include "frame-pacing.h"

/* obs-rust/obs-studio#6567: a 120-240 Hz Wayland display captured into a
 * 60 fps canvas. The compositor sends two to four frames per OBS video tick,
 * so the pacer's queue is always full when a tick arrives. Popping the oldest
 * waiting frame then draws a frame one or two compositor frames older than
 * the newest one on every tick, forever (+8 to +33 ms of capture latency).
 * A source sustained faster than the output must draw its newest frame. */

#define OBS_INTERVAL_NS 16666667ULL /* 60 fps output */
#define WARMUP_TICKS 10
#define SIM_TICKS 600
#define MAX_SIM_FRAMES (SIM_TICKS * 5)

struct sim_result {
	int max_lag;   /* compositor frames between the newest and the drawn */
	int lag_ticks; /* ticks that drew anything but the newest frame */
	int dups;
	int released[MAX_SIM_FRAMES];
	int pushed;
};

static uint32_t lcg(uint32_t *seed)
{
	*seed = *seed * 1664525u + 1013904223u;
	return *seed >> 8;
}

static int64_t next_jitter(uint32_t *seed, int64_t jitter_ns)
{
	if (!jitter_ns)
		return 0;
	return (int64_t)(lcg(seed) % (uint32_t)(2 * jitter_ns + 1)) - jitter_ns;
}

static void note_released(struct sim_result *r, uint64_t frame)
{
	if (frame == OBS_PW_FRAME_NONE)
		return;
	assert_true(frame < (uint64_t)r->pushed);
	r->released[frame]++;
}

static void simulate(uint64_t source_interval_ns, int64_t phase_ns, int64_t jitter_ns, struct sim_result *r)
{
	struct obs_pw_frame_pacer pacer;
	uint32_t seed = 6567;
	uint64_t prev = OBS_PW_FRAME_NONE;
	uint64_t next_arrival;

	*r = (struct sim_result){0};
	obs_pw_frame_pacer_init(&pacer);
	next_arrival = source_interval_ns + phase_ns + next_jitter(&seed, jitter_ns);

	for (int n = 1; n <= SIM_TICKS; n++) {
		uint64_t tick_time = n * OBS_INTERVAL_NS;
		uint64_t released;
		uint64_t drawn;

		while (next_arrival <= tick_time && r->pushed < MAX_SIM_FRAMES) {
			note_released(r, obs_pw_frame_pacer_push(&pacer, r->pushed++));
			next_arrival = (r->pushed + 1) * source_interval_ns + phase_ns + next_jitter(&seed, jitter_ns);
		}

		drawn = obs_pw_frame_pacer_tick(&pacer, &released);
		note_released(r, released);
		if (drawn == OBS_PW_FRAME_NONE)
			continue;
		assert_int_equal(r->released[drawn], 0);

		if (n > WARMUP_TICKS) {
			int lag = r->pushed - 1 - (int)drawn;

			if (lag > r->max_lag)
				r->max_lag = lag;
			if (lag > 0)
				r->lag_ticks++;
			if (drawn == prev)
				r->dups++;
			if (prev != OBS_PW_FRAME_NONE)
				assert_true(drawn >= prev);
		}
		prev = drawn;
	}

	uint64_t flushed[OBS_PW_FRAME_PACER_MAX_FRAMES + 1];
	size_t count = obs_pw_frame_pacer_flush(&pacer, flushed);

	for (size_t i = 0; i < count; i++)
		note_released(r, flushed[i]);
	for (int f = 0; f < r->pushed; f++)
		assert_int_equal(r->released[f], 1);
}

static void run_refresh(uint64_t hz, int64_t jitter_ns)
{
	const uint64_t interval = 1000000000ULL / hz;
	struct sim_result r;
	int worst_lag = 0, worst_lag_ticks = 0, worst_dups = 0;

	for (int64_t phase = 0; phase < (int64_t)interval; phase += 500000) {
		simulate(interval, phase, jitter_ns, &r);
		if (r.max_lag > worst_lag)
			worst_lag = r.max_lag;
		if (r.lag_ticks > worst_lag_ticks)
			worst_lag_ticks = r.lag_ticks;
		if (r.dups > worst_dups)
			worst_dups = r.dups;
	}

	print_message("%u Hz source, +-%lld ns jitter: worst lag %d frames on %d of %d ticks, %d duplicates\n",
		      (unsigned)hz, (long long)jitter_ns, worst_lag, worst_lag_ticks, SIM_TICKS - WARMUP_TICKS,
		      worst_dups);
	/* At most one compositor frame (under one output tick) behind, and only
	 * on the odd tick where jitter delays the second frame of an interval. */
	assert_true(worst_lag <= 1);
	assert_true(worst_lag_ticks * 20 <= SIM_TICKS - WARMUP_TICKS);
	assert_int_equal(worst_dups, 0);
}

static void steady_120hz_source_draws_its_newest_frame(void **state)
{
	UNUSED_PARAMETER(state);
	run_refresh(120, 0);
}

static void steady_144hz_source_draws_its_newest_frame(void **state)
{
	UNUSED_PARAMETER(state);
	run_refresh(144, 0);
}

static void steady_240hz_source_draws_its_newest_frame(void **state)
{
	UNUSED_PARAMETER(state);
	run_refresh(240, 0);
}

static void jittery_120hz_source_stays_within_one_frame(void **state)
{
	UNUSED_PARAMETER(state);
	run_refresh(120, 500000);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(steady_120hz_source_draws_its_newest_frame),
		cmocka_unit_test(steady_144hz_source_draws_its_newest_frame),
		cmocka_unit_test(steady_240hz_source_draws_its_newest_frame),
		cmocka_unit_test(jittery_120hz_source_stays_within_one_frame),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
