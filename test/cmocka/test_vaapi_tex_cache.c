#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>

#include <util/c99defs.h>

#include "vaapi-tex-cache.h"

/* #6572: the VAAPI texture encoder exported each pool surface as DMA-BUF and
 * imported it as new textures (EGLImages) on every frame, then destroyed
 * them. The cache keeps one import per surface until its key changes or the
 * encoder is torn down. */

struct releases {
	int count;
	void *last;
};

static void count_release(void *texture, void *param)
{
	struct releases *r = param;
	r->count++;
	r->last = texture;
}

static int tex_a, tex_b, tex_c;

static void miss_then_hit_reuses_import(void **state)
{
	UNUSED_PARAMETER(state);
	struct releases r = {0};
	static struct vaapi_tex_cache cache;
	vaapi_tex_cache_init(&cache, count_release, &r);

	struct vaapi_tex_cache_key key = {.surface = 7, .width = 1920, .height = 1080, .format = 1};
	assert_null(vaapi_tex_cache_get(&cache, &key));

	void *texs[2] = {&tex_a, &tex_b};
	const struct vaapi_tex_cache_entry *put = vaapi_tex_cache_put(&cache, &key, texs, 2);
	assert_non_null(put);

	const struct vaapi_tex_cache_entry *hit = vaapi_tex_cache_get(&cache, &key);
	assert_non_null(hit);
	assert_int_equal(hit->num_textures, 2);
	assert_ptr_equal(hit->textures[0], &tex_a);
	assert_ptr_equal(hit->textures[1], &tex_b);
	assert_int_equal(r.count, 0);

	vaapi_tex_cache_clear(&cache);
	assert_int_equal(r.count, 2);
}

static void other_surface_is_a_miss(void **state)
{
	UNUSED_PARAMETER(state);
	struct releases r = {0};
	static struct vaapi_tex_cache cache;
	vaapi_tex_cache_init(&cache, count_release, &r);

	struct vaapi_tex_cache_key k1 = {.surface = 1, .width = 64, .height = 64, .format = 1};
	struct vaapi_tex_cache_key k2 = {.surface = 2, .width = 64, .height = 64, .format = 1};
	void *texs[1] = {&tex_a};
	vaapi_tex_cache_put(&cache, &k1, texs, 1);
	assert_null(vaapi_tex_cache_get(&cache, &k2));
	assert_non_null(vaapi_tex_cache_get(&cache, &k1));
	assert_int_equal(r.count, 0);
	vaapi_tex_cache_clear(&cache);
	assert_int_equal(r.count, 1);
}

static void size_or_format_change_releases_stale(void **state)
{
	UNUSED_PARAMETER(state);
	struct releases r = {0};
	static struct vaapi_tex_cache cache;
	vaapi_tex_cache_init(&cache, count_release, &r);

	struct vaapi_tex_cache_key key = {.surface = 3, .width = 1280, .height = 720, .format = 1};
	void *texs[1] = {&tex_a};
	vaapi_tex_cache_put(&cache, &key, texs, 1);

	struct vaapi_tex_cache_key resized = key;
	resized.width = 1920;
	assert_null(vaapi_tex_cache_get(&cache, &resized));
	assert_int_equal(r.count, 1);
	assert_ptr_equal(r.last, &tex_a);
	assert_null(vaapi_tex_cache_get(&cache, &key));

	void *texs2[1] = {&tex_b};
	vaapi_tex_cache_put(&cache, &resized, texs2, 1);
	struct vaapi_tex_cache_key reformatted = resized;
	reformatted.format = 2;
	assert_null(vaapi_tex_cache_get(&cache, &reformatted));
	assert_int_equal(r.count, 2);
	assert_ptr_equal(r.last, &tex_b);

	vaapi_tex_cache_clear(&cache);
	assert_int_equal(r.count, 2);
}

static void full_cache_evicts_oldest(void **state)
{
	UNUSED_PARAMETER(state);
	struct releases r = {0};
	static struct vaapi_tex_cache cache;
	vaapi_tex_cache_init(&cache, count_release, &r);

	void *texs[1] = {&tex_a};
	for (uint32_t i = 0; i < VAAPI_TEX_CACHE_MAX_ENTRIES; i++) {
		struct vaapi_tex_cache_key k = {.surface = i, .width = 8, .height = 8, .format = 1};
		vaapi_tex_cache_put(&cache, &k, texs, 1);
	}
	assert_int_equal(r.count, 0);

	struct vaapi_tex_cache_key extra = {.surface = 1000, .width = 8, .height = 8, .format = 1};
	void *texs_c[1] = {&tex_c};
	vaapi_tex_cache_put(&cache, &extra, texs_c, 1);
	assert_int_equal(r.count, 1);
	struct vaapi_tex_cache_key first = {.surface = 0, .width = 8, .height = 8, .format = 1};
	assert_null(vaapi_tex_cache_get(&cache, &first));
	assert_non_null(vaapi_tex_cache_get(&cache, &extra));

	vaapi_tex_cache_clear(&cache);
	assert_int_equal(r.count, VAAPI_TEX_CACHE_MAX_ENTRIES + 1);
	vaapi_tex_cache_clear(&cache);
	assert_int_equal(r.count, VAAPI_TEX_CACHE_MAX_ENTRIES + 1);
}

static void null_textures_are_not_released(void **state)
{
	UNUSED_PARAMETER(state);
	struct releases r = {0};
	static struct vaapi_tex_cache cache;
	vaapi_tex_cache_init(&cache, count_release, &r);

	struct vaapi_tex_cache_key key = {.surface = 5, .width = 8, .height = 8, .format = 1};
	void *texs[2] = {&tex_a, NULL};
	vaapi_tex_cache_put(&cache, &key, texs, 2);
	vaapi_tex_cache_clear(&cache);
	assert_int_equal(r.count, 1);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(miss_then_hit_reuses_import),          cmocka_unit_test(other_surface_is_a_miss),
		cmocka_unit_test(size_or_format_change_releases_stale), cmocka_unit_test(full_cache_evicts_oldest),
		cmocka_unit_test(null_textures_are_not_released),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
