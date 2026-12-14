/* qsv_mids_alloc() (plugins/obs-qsv11/qsv-mids.h, #6772): the mids array the
 * VA-API simple_alloc() gives oneVPL. It holds one slot per surface and, after
 * them, the pointer to the surface_info array that simple_free() reads back.
 *
 * The test writes and reads every slot, the trailing one too, for several
 * surface counts. Built with AddressSanitizer, a short array is a
 * heap-buffer-overflow. No QSV hardware or VA-API is needed. */
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>

#include "qsv-mids.h"

static void holds_a_slot_per_surface_and_the_trailing_one(void **state)
{
	(void)state;

	static const unsigned int counts[] = {0, 1, 2, 3, 7, 16, 63};
	for (size_t c = 0; c < sizeof(counts) / sizeof(counts[0]); c++) {
		unsigned int num = counts[c];
		print_message("%u surfaces\n", num);

		void **mids = qsv_mids_alloc(num);
		assert_non_null(mids);

		for (unsigned int i = 0; i <= num; i++)
			mids[i] = (void *)(uintptr_t)(0x1000 + i);
		for (unsigned int i = 0; i <= num; i++)
			assert_ptr_equal(mids[i], (void *)(uintptr_t)(0x1000 + i));

		bfree(mids);
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(holds_a_slot_per_surface_and_the_trailing_one),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
