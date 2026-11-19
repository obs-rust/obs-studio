/* Characterize obs_encoder_get_weak_encoder before its Rust swap (#5281).
 * Run unchanged against hybrid libobs and libobs-c-reference. The real private
 * layouts and native-long atomics pin ownership, not an imitation refcount. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

static unsigned log_count;

#if defined(__GNUC__) || defined(__clang__)
static void capture_log(int level, const char *format, va_list args, void *param) __attribute__((format(printf, 2, 0)));
#endif
static void capture_log(int level, const char *format, va_list args, void *param)
{
	(void)level;
	(void)format;
	(void)args;
	(void)param;
	log_count++;
}

static obs_weak_encoder_t *acquire_weak(obs_encoder_t *encoder)
{
	log_handler_t old_handler;
	void *old_param;
	base_get_log_handler(&old_handler, &old_param);
	log_count = 0;
	base_set_log_handler(capture_log, NULL);
	obs_weak_encoder_t *weak = obs_encoder_get_weak_encoder(encoder);
	base_set_log_handler(old_handler, old_param);
	assert_int_equal(log_count, 0);
	return weak;
}

static void null_encoder(void **state)
{
	(void)state;
	assert_null(acquire_weak(NULL));
}

static void exact_control_and_counts(void **state)
{
	(void)state;
	struct obs_encoder encoder = {0};
	struct obs_encoder other = {0};
	struct obs_weak_encoder control = {0};
	unsigned char before[sizeof(encoder)];
	control.ref.refs = 7;
	control.ref.weak_refs = 3;
	/* Characterized, not endorsed: acquisition reads context.control, not
	 * the weak object's back-pointer (which the identity predicate reads). */
	control.encoder = &other;
	encoder.context.control = (struct obs_weak_object *)&control;
	memcpy(before, &encoder, sizeof(encoder));
	long allocations = bnum_allocs();

	for (long i = 0; i < 3; i++) {
		assert_int_equal(os_atomic_load_long(&control.ref.weak_refs), 3 + i);
		assert_int_equal(os_atomic_load_long(&control.ref.refs), 7);
		assert_ptr_equal(acquire_weak(&encoder), &control);
		assert_int_equal(os_atomic_load_long(&control.ref.weak_refs), 4 + i);
		assert_int_equal(os_atomic_load_long(&control.ref.refs), 7);
		assert_ptr_equal(control.encoder, &other);
		assert_memory_equal(before, &encoder, sizeof(encoder));
		assert_int_equal(bnum_allocs(), allocations);
	}
	/* Balance only the acquired weak refs; the stack control retains its
	 * original references and is never passed to a freeing final release. */
	for (long i = 0; i < 3; i++)
		obs_weak_encoder_release(&control);
	assert_int_equal(os_atomic_load_long(&control.ref.weak_refs), 3);
	assert_int_equal(os_atomic_load_long(&control.ref.refs), 7);
}

static void null_control(void **state)
{
	(void)state;
	struct obs_encoder encoder = {0};
	unsigned char before[sizeof(encoder)];
	memcpy(before, &encoder, sizeof(encoder));
	assert_null(acquire_weak(&encoder));
	assert_memory_equal(before, &encoder, sizeof(encoder));
}

static void handles_outlive_encoder(void **state)
{
	(void)state;
	/* An unknown ID still creates OBS's real placeholder encoder/control.
	 * No plugin or configured video device is required for its lifecycle. */
	obs_encoder_t *encoder = obs_video_encoder_create("weak_acquisition_missing_encoder", "weak owner", NULL, NULL);
	assert_non_null(encoder);
	struct obs_weak_encoder *control = (struct obs_weak_encoder *)encoder->context.control;
	assert_non_null(control);
	assert_int_equal(os_atomic_load_long(&control->ref.refs), 0);
	assert_int_equal(os_atomic_load_long(&control->ref.weak_refs), 0);
	unsigned char before[sizeof(*encoder)];
	memcpy(before, encoder, sizeof(*encoder));

	obs_weak_encoder_t *first = acquire_weak(encoder);
	assert_ptr_equal(first, control);
	assert_int_equal(os_atomic_load_long(&control->ref.refs), 0);
	assert_int_equal(os_atomic_load_long(&control->ref.weak_refs), 1);
	obs_weak_encoder_t *second = acquire_weak(encoder);
	assert_ptr_equal(second, control);
	assert_int_equal(os_atomic_load_long(&control->ref.refs), 0);
	assert_int_equal(os_atomic_load_long(&control->ref.weak_refs), 2);
	assert_memory_equal(before, encoder, sizeof(*encoder));

	obs_encoder_release(encoder);
	/* OBS stores owner counts minus one: -1 is expired. The two acquired
	 * handles retain the real control after its implicit owner ref is gone. */
	assert_int_equal(os_atomic_load_long(&control->ref.refs), -1);
	assert_int_equal(os_atomic_load_long(&control->ref.weak_refs), 1);
	assert_null(obs_weak_encoder_get_encoder(first));
	assert_int_equal(os_atomic_load_long(&control->ref.refs), -1);
	obs_weak_encoder_release(first);
	assert_int_equal(os_atomic_load_long(&control->ref.weak_refs), 0);
	assert_null(obs_weak_encoder_get_encoder(second));
	obs_weak_encoder_release(second);
}

int main(void)
{
	if (!obs_startup("en-US", NULL, NULL))
		return 1;
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(null_encoder),
		cmocka_unit_test(exact_control_and_counts),
		cmocka_unit_test(null_control),
		cmocka_unit_test(handles_outlive_encoder),
	};
	int result = cmocka_run_group_tests(tests, NULL, NULL);
	obs_shutdown();
	return result;
}
