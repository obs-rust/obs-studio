/* mac-virtualcam: regression tests for untrusted shared-memory header
 * mutations, ring-counter corruption, and segment ownership/permission checks
 * (#6489). Kept separate from test_mac_vmic_shm.c so existing C tests stay
 * untouched. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include "vmic-shm.h"

#define CANARY 0xa5
#define SLACK_FLOATS 4096u
#define RING_CHANNELS 2u
#define RING_CAPACITY 4u

struct guarded_ring {
	struct vmic_shm *shm;
	struct vmic_shm_view view;
	size_t validated;
	unsigned char *slack;
	size_t slack_size;
};

static struct guarded_ring make_guarded_ring(void)
{
	struct guarded_ring g;
	g.validated = vmic_shm_size(RING_CHANNELS, RING_CAPACITY);
	g.slack_size = SLACK_FLOATS * sizeof(float);
	g.shm = calloc(1, g.validated + g.slack_size);
	assert_non_null(g.shm);
	vmic_shm_init(g.shm, 48000, RING_CHANNELS, RING_CAPACITY);
	assert_true(vmic_shm_attach_view(g.shm, g.validated, RING_CHANNELS, &g.view));
	g.slack = (unsigned char *)g.shm + g.validated;
	memset(g.slack, CANARY, g.slack_size);
	return g;
}

static void assert_canary_intact(const unsigned char *bytes, size_t size)
{
	for (size_t i = 0; i < size; i++) {
		if (bytes[i] != CANARY) {
			fprintf(stderr, "byte %zu past the validated region was changed\n", i);
			fail();
		}
	}
}

static void write_stays_inside_validated_ring_when_channels_grow(void **state)
{
	(void)state;
	struct guarded_ring g = make_guarded_ring();
	float data[64] = {1.0f, 2.0f};

	g.shm->channels = 64;
	assert_true(vmic_shm_write_view(&g.view, data, 1, RING_CHANNELS, 1));
	assert_canary_intact(g.slack, g.slack_size);
	free(g.shm);
}

static void write_stays_inside_validated_ring_when_capacity_grows(void **state)
{
	(void)state;
	struct guarded_ring g = make_guarded_ring();
	const float data[RING_CHANNELS] = {1.0f, 2.0f};

	g.shm->capacity = 1000;
	atomic_store(&g.shm->write_frame, 500);
	atomic_store(&g.shm->read_frame, 500);
	assert_true(vmic_shm_write_view(&g.view, data, 1, RING_CHANNELS, 1));
	assert_canary_intact(g.slack, g.slack_size);
	free(g.shm);
}

static void read_stays_inside_callers_buffer_when_channels_grow(void **state)
{
	(void)state;
	struct guarded_ring g = make_guarded_ring();
	const float data[RING_CHANNELS] = {1.0f, 2.0f};
	float out[128];
	const size_t asked = RING_CHANNELS * sizeof(float);

	assert_true(vmic_shm_write_view(&g.view, data, 1, RING_CHANNELS, 1));
	memset(out, CANARY, sizeof(out));
	g.shm->channels = 64;
	assert_int_equal(vmic_shm_read_view(&g.view, out, 1, RING_CHANNELS), 1);
	assert_true(out[0] == 1.0f);
	assert_true(out[1] == 2.0f);
	assert_canary_intact((const unsigned char *)out + asked, sizeof(out) - asked);
	free(g.shm);
}

static void corrupted_ring_counters_are_clamped_safely(void **state)
{
	(void)state;
	struct guarded_ring g = make_guarded_ring();
	const float data[RING_CHANNELS] = {0.5f, -0.5f};
	float out[RING_CAPACITY * RING_CHANNELS];

	/* w - r > capacity must not underflow free-space check or read OOB. */
	atomic_store(&g.shm->write_frame, 100000);
	atomic_store(&g.shm->read_frame, 0);
	assert_false(vmic_shm_write_view(&g.view, data, 1, RING_CHANNELS, 1));
	memset(out, CANARY, sizeof(out));
	assert_int_equal(vmic_shm_read_view(&g.view, out, RING_CAPACITY, RING_CHANNELS), 0);
	for (size_t i = 0; i < RING_CAPACITY * RING_CHANNELS; i++) {
		assert_true(out[i] == 0.0f);
	}
	assert_canary_intact(g.slack, g.slack_size);

	/* r > w (uint64 underflow) must also be rejected safely. */
	atomic_store(&g.shm->write_frame, 2);
	atomic_store(&g.shm->read_frame, 10);
	assert_false(vmic_shm_write_view(&g.view, data, 1, RING_CHANNELS, 1));
	assert_int_equal(vmic_shm_read_view(&g.view, out, 1, RING_CHANNELS), 0);
	assert_canary_intact(g.slack, g.slack_size);

	free(g.shm);
}

static void stat_policy_rejects_wrong_owner_and_writable_modes(void **state)
{
	(void)state;
	const size_t req = vmic_shm_size(RING_CHANNELS, RING_CAPACITY);
	assert_true(vmic_shm_stat_trusted(501, 501, 0600, req, req));
	assert_false(vmic_shm_stat_trusted(502, 501, 0600, req, req));
	assert_false(vmic_shm_stat_trusted(501, 501, 0666, req, req));
	assert_false(vmic_shm_stat_trusted(501, 501, 0660, req, req));
	assert_false(vmic_shm_stat_trusted(501, 501, 0600, req - 4, req));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(write_stays_inside_validated_ring_when_channels_grow),
		cmocka_unit_test(write_stays_inside_validated_ring_when_capacity_grows),
		cmocka_unit_test(read_stays_inside_callers_buffer_when_channels_grow),
		cmocka_unit_test(corrupted_ring_counters_are_clamped_safely),
		cmocka_unit_test(stat_policy_rejects_wrong_owner_and_writable_modes),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
