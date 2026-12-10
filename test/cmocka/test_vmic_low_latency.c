#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include "plugins/mac-virtualcam/src/common/vmic-shm.h"
#include "plugins/win-dshow/vmic-route.h"

static void test_mac_vmic_shm_period_and_wraparound(void **state)
{
	(void)state;
	const uint32_t cap = 64;
	const uint32_t ch = 2;
	size_t bytes = vmic_shm_size(ch, cap);
	struct vmic_shm *shm = calloc(1, bytes);
	assert_non_null(shm);

	vmic_shm_init(shm, 48000, ch, cap);
	/* Default period is low-latency 128 frames. */
	assert_int_equal(vmic_shm_effective_period(shm), VMIC_SHM_PERIOD_LOW_LATENCY);

	vmic_shm_set_period(shm, VMIC_SHM_PERIOD_LEGACY);
	assert_int_equal(vmic_shm_effective_period(shm), VMIC_SHM_PERIOD_LEGACY);

	vmic_shm_set_period(shm, 16);
	assert_int_equal(vmic_shm_effective_period(shm), VMIC_SHM_PERIOD_LOW_LATENCY);

	/* Fill 48 frames, read 40, then write 44 across the wrap boundary. */
	float in[48 * 2];
	float out[48 * 2];
	for (uint32_t i = 0; i < 48 * 2; i++) {
		in[i] = (float)(i + 1);
	}
	assert_true(vmic_shm_write(shm, in, 48, 100));
	assert_int_equal(vmic_shm_read(shm, out, 40), 40);
	for (uint32_t i = 0; i < 40 * 2; i++) {
		assert_true(out[i] == in[i]);
	}

	float wrap_in[44 * 2];
	for (uint32_t i = 0; i < 44 * 2; i++) {
		wrap_in[i] = (float)(1000 + i);
	}
	assert_true(vmic_shm_write(shm, wrap_in, 44, 200));

	/* Remaining 8 old + 44 wrapped = 52 frames total. */
	float total_out[56 * 2];
	uint32_t got = vmic_shm_read(shm, total_out, 56);
	assert_int_equal(got, 52);
	for (uint32_t i = 0; i < 8 * 2; i++) {
		assert_true(total_out[i] == in[40 * 2 + i]);
	}
	for (uint32_t i = 0; i < 44 * 2; i++) {
		assert_true(total_out[8 * 2 + i] == wrap_in[i]);
	}
	/* Trailing 4 frames padded with silence. */
	for (uint32_t i = 52 * 2; i < 56 * 2; i++) {
		assert_true(total_out[i] == 0.0f);
	}

	free(shm);
}

static void test_win_vmic_backend_policy_and_ring_wrap(void **state)
{
	(void)state;

	/* Auto resolves to WASAPI Low-Latency when IAudioClient3 is available, or ASIO if target is ASIO. */
	assert_int_equal(vmic_win_resolve_backend("auto", true, true, false), VMIC_WIN_BACKEND_WASAPI_LOW_LATENCY);
	assert_int_equal(vmic_win_resolve_backend("auto", true, true, true), VMIC_WIN_BACKEND_ASIO);
	assert_int_equal(vmic_win_resolve_backend("auto", false, false, false), VMIC_WIN_BACKEND_WASAPI_LEGACY);
	assert_int_equal(vmic_win_resolve_backend("wasapi_legacy", true, true, true), VMIC_WIN_BACKEND_WASAPI_LEGACY);
	assert_int_equal(vmic_win_resolve_backend("asio", true, true, false), VMIC_WIN_BACKEND_ASIO);
	assert_int_equal(vmic_win_resolve_backend("wasapi_low_latency", false, true, false),
			 VMIC_WIN_BACKEND_WASAPI_LEGACY);

	/* Contiguous wraparound on vmic_ring. */
	float storage[16] = {0};
	struct vmic_ring r = {.buf = storage, .cap = 16, .head = 0, .len = 0};
	float a[10];
	for (size_t i = 0; i < 10; i++) {
		a[i] = (float)(i + 1);
	}
	assert_true(vmic_ring_push(&r, a, 10));
	float out[12] = {0};
	assert_int_equal(vmic_ring_pop(&r, out, 8), 8);
	for (size_t i = 0; i < 8; i++) {
		assert_true(out[i] == a[i]);
	}
	/* Now head=8, len=2; pushing 12 wraps across index 16 -> 0. */
	float b[12];
	for (size_t i = 0; i < 12; i++) {
		b[i] = (float)(100 + i);
	}
	assert_true(vmic_ring_push(&r, b, 12));
	float out2[14] = {0};
	assert_int_equal(vmic_ring_pop(&r, out2, 14), 14);
	assert_true(out2[0] == 9.0f);
	assert_true(out2[1] == 10.0f);
	for (size_t i = 0; i < 12; i++) {
		assert_true(out2[2 + i] == b[i]);
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_mac_vmic_shm_period_and_wraparound),
		cmocka_unit_test(test_win_vmic_backend_policy_and_ring_wrap),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
