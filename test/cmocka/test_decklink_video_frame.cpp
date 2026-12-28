/* decklink: OBSVideoFrame allocates its pixel buffer with new[] and its
 * destructor released it with scalar delete. Mixing array new with scalar
 * delete is undefined behaviour; AddressSanitizer reports it as
 * alloc-dealloc-mismatch. Upstream obsproject/obs-studio#14371 describes it.
 *
 * The real OBSVideoFrame.cpp is compiled in as its own unit (the test
 * graph lists it). The test replaces the global allocation functions so it
 * can see which form of delete frees the buffer the constructor's new[]
 * handed out. No DeckLink device or driver is needed: the frame is only
 * constructed and destroyed. */

/* The C++ headers go first: cmocka.h defines macros (fail, ...) that clash
 * with libstdc++. */
#include "plugins/decklink/OBSVideoFrame.h"

#include <cstdlib>
#include <new>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

/* The last block operator new[] handed out while a frame was being built,
 * and how it was freed. */
static bool tracking;
static void *array_block;
static int array_block_scalar_deletes;
static int array_block_array_deletes;

void *operator new(size_t size)
{
	void *p = malloc(size ? size : 1);
	if (!p) {
		throw std::bad_alloc();
	}
	return p;
}

void *operator new[](size_t size)
{
	void *p = malloc(size ? size : 1);
	if (!p) {
		throw std::bad_alloc();
	}
	if (tracking) {
		array_block = p;
	}
	return p;
}

static void note_delete(void *p, bool array)
{
	if (p && p == array_block) {
		if (array) {
			array_block_array_deletes++;
		} else {
			array_block_scalar_deletes++;
		}
		array_block = nullptr;
	}
	free(p);
}

void operator delete(void *p) noexcept
{
	note_delete(p, false);
}

void operator delete(void *p, size_t) noexcept
{
	note_delete(p, false);
}

void operator delete[](void *p) noexcept
{
	note_delete(p, true);
}

void operator delete[](void *p, size_t) noexcept
{
	note_delete(p, true);
}

static void frame_buffer_is_freed_with_array_delete(void **state)
{
	(void)state;

	array_block = nullptr;
	array_block_scalar_deletes = 0;
	array_block_array_deletes = 0;

	tracking = true;
	OBSVideoFrame *frame = new OBSVideoFrame(64, 32, bmdFormat8BitBGRA);
	tracking = false;

	void *bytes = nullptr;
	assert_int_equal(frame->GetBytes(&bytes), S_OK);
	assert_non_null(bytes);
	assert_ptr_equal(bytes, array_block);

	delete frame;

	assert_int_equal(array_block_scalar_deletes, 0);
	assert_int_equal(array_block_array_deletes, 1);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(frame_buffer_is_freed_with_array_delete),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
