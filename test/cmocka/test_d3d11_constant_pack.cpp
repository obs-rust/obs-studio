#include <cstdlib>
#include <new>
#include <vector>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

#include "d3d11-constant-pack.hpp"

/* obs-rust/obs-studio#6562: gs_shader::UploadParams() packed every draw's
 * shader constants into a fresh std::vector, one heap allocation and free per
 * shader per draw. The pack buffer now lives on the shader and is reused. */

static size_t allocations;

void *operator new(size_t size)
{
	allocations++;
	if (void *p = std::malloc(size ? size : 1)) {
		return p;
	}
	throw std::bad_alloc();
}

void operator delete(void *p) noexcept
{
	std::free(p);
}

void operator delete(void *p, size_t) noexcept
{
	std::free(p);
}

static void pack_frame(ShaderConstantPack &pack, const std::vector<uint8_t> &a, const std::vector<uint8_t> &b)
{
	pack.Reset(32);
	pack.Put(0, a);
	pack.Put(16, b);
}

static void test_packs_with_padding(void **state)
{
	(void)state;
	ShaderConstantPack pack;
	std::vector<uint8_t> a{1, 2, 3, 4};
	std::vector<uint8_t> b(16, 7);

	pack_frame(pack, a, b);
	assert_int_equal(pack.data.size(), 32);
	assert_int_equal(pack.data[0], 1);
	assert_int_equal(pack.data[3], 4);
	for (size_t i = 4; i < 16; i++) {
		assert_int_equal(pack.data[i], 0);
	}
	for (size_t i = 16; i < 32; i++) {
		assert_int_equal(pack.data[i], 7);
	}
}

static void test_repeat_draw_does_not_allocate(void **state)
{
	(void)state;
	ShaderConstantPack pack;
	std::vector<uint8_t> a{1, 2, 3, 4};
	std::vector<uint8_t> b(16, 7);

	pack_frame(pack, a, b);

	size_t before = allocations;
	for (int draw = 0; draw < 100; draw++) {
		pack_frame(pack, a, b);
	}
	assert_int_equal(allocations - before, 0);
	assert_int_equal(pack.data.size(), 32);
	assert_int_equal(pack.data[16], 7);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_packs_with_padding),
		cmocka_unit_test(test_repeat_draw_does_not_allocate),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
