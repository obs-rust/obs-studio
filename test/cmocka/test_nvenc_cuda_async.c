#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>
#include <cmocka.h>

#include <nvenc-cuda-pool.h>

/* ------------------------------------------------------------------------- */
/* Mock OpenGL -> CUDA interop state                                         */
/* ------------------------------------------------------------------------- */

enum gl_event_kind {
	EV_ENTER_GFX = 1,
	EV_GET_RES,
	EV_MAP,
	EV_GET_ARRAY,
	EV_MEMCPY_SYNC,
	EV_MEMCPY_ASYNC,
	EV_UNMAP,
	EV_LEAVE_GFX,
	EV_STREAM_SYNC,
};

struct gl_event {
	enum gl_event_kind kind;
	void *stream;
	size_t dst_y;
	size_t width_bytes;
	size_t height;
	bool in_graphics;
};

struct mock_gl_state {
	bool in_graphics;
	int enter_count;
	int leave_count;
	int map_count;
	int unmap_count;
	int sync_memcpy_count;
	int async_memcpy_count;
	int stream_sync_count;
	int stream_sync_in_graphics;

	int fail_get_res;
	int fail_map;
	int fail_memcpy_at; /* 1-based copy index to fail */
	int memcpy_seen;

	void *fake_res[2];
	void *fake_arr[2];

	struct gl_event events[32];
	size_t event_count;
};

static void record_gl_event(struct mock_gl_state *st, enum gl_event_kind kind, void *stream, size_t dst_y,
			    size_t width_bytes, size_t height)
{
	if (st->event_count < 32) {
		struct gl_event *e = &st->events[st->event_count++];
		e->kind = kind;
		e->stream = stream;
		e->dst_y = dst_y;
		e->width_bytes = width_bytes;
		e->height = height;
		e->in_graphics = st->in_graphics;
	}
}

static void mock_enter_graphics(void *ctx)
{
	struct mock_gl_state *st = ctx;
	assert_false(st->in_graphics);
	st->in_graphics = true;
	st->enter_count++;
	record_gl_event(st, EV_ENTER_GFX, NULL, 0, 0, 0);
}

static void mock_leave_graphics(void *ctx)
{
	struct mock_gl_state *st = ctx;
	assert_true(st->in_graphics);
	record_gl_event(st, EV_LEAVE_GFX, NULL, 0, 0, 0);
	st->in_graphics = false;
	st->leave_count++;
}

static int mock_get_resources(void *res_out[2], void *ctx)
{
	struct mock_gl_state *st = ctx;
	assert_true(st->in_graphics);
	record_gl_event(st, EV_GET_RES, NULL, 0, 0, 0);
	if (st->fail_get_res)
		return st->fail_get_res;
	res_out[0] = st->fake_res[0];
	res_out[1] = st->fake_res[1];
	return 0;
}

static int mock_graphics_map(unsigned int count, void *const *resources, void *stream, void *ctx)
{
	struct mock_gl_state *st = ctx;
	assert_true(st->in_graphics);
	assert_int_equal(count, 2);
	assert_ptr_equal(resources[0], st->fake_res[0]);
	assert_ptr_equal(resources[1], st->fake_res[1]);
	st->map_count++;
	record_gl_event(st, EV_MAP, stream, 0, 0, 0);
	return st->fail_map;
}

static int mock_graphics_get_mapped_array(void **array_out, void *resource, void *ctx)
{
	struct mock_gl_state *st = ctx;
	assert_true(st->in_graphics);
	record_gl_event(st, EV_GET_ARRAY, NULL, 0, 0, 0);
	if (resource == st->fake_res[0]) {
		*array_out = st->fake_arr[0];
		return 0;
	}
	if (resource == st->fake_res[1]) {
		*array_out = st->fake_arr[1];
		return 0;
	}
	return -2;
}

static int mock_gl_memcpy_sync(void *src_array, void *dst_array, size_t dst_y, size_t width_bytes, size_t height,
			       void *ctx)
{
	struct mock_gl_state *st = ctx;
	(void)src_array;
	(void)dst_array;
	assert_true(st->in_graphics);
	st->sync_memcpy_count++;
	st->memcpy_seen++;
	record_gl_event(st, EV_MEMCPY_SYNC, NULL, dst_y, width_bytes, height);
	if (st->fail_memcpy_at && st->memcpy_seen == st->fail_memcpy_at)
		return 700;
	return 0;
}

static int mock_gl_memcpy_async(void *src_array, void *dst_array, size_t dst_y, size_t width_bytes, size_t height,
				void *stream, void *ctx)
{
	struct mock_gl_state *st = ctx;
	(void)src_array;
	(void)dst_array;
	assert_true(st->in_graphics);
	assert_non_null(stream);
	st->async_memcpy_count++;
	st->memcpy_seen++;
	record_gl_event(st, EV_MEMCPY_ASYNC, stream, dst_y, width_bytes, height);
	if (st->fail_memcpy_at && st->memcpy_seen == st->fail_memcpy_at)
		return 701;
	return 0;
}

static int mock_graphics_unmap(unsigned int count, void *const *resources, void *stream, void *ctx)
{
	struct mock_gl_state *st = ctx;
	assert_true(st->in_graphics);
	assert_int_equal(count, 2);
	(void)resources;
	st->unmap_count++;
	record_gl_event(st, EV_UNMAP, stream, 0, 0, 0);
	return 0;
}

static int mock_gl_stream_sync(void *stream, void *ctx)
{
	struct mock_gl_state *st = ctx;
	assert_non_null(stream);
	st->stream_sync_count++;
	if (st->in_graphics)
		st->stream_sync_in_graphics++;
	record_gl_event(st, EV_STREAM_SYNC, stream, 0, 0, 0);
	return 0;
}

static void init_mock_gl(struct mock_gl_state *st, struct nvenc_cuda_gl_ops *ops)
{
	static int res0, res1, arr0, arr1;
	memset(st, 0, sizeof(*st));
	st->fake_res[0] = &res0;
	st->fake_res[1] = &res1;
	st->fake_arr[0] = &arr0;
	st->fake_arr[1] = &arr1;

	memset(ops, 0, sizeof(*ops));
	ops->enter_graphics = mock_enter_graphics;
	ops->leave_graphics = mock_leave_graphics;
	ops->get_resources = mock_get_resources;
	ops->graphics_map = mock_graphics_map;
	ops->graphics_get_mapped_array = mock_graphics_get_mapped_array;
	ops->memcpy2d_array_sync = mock_gl_memcpy_sync;
	ops->memcpy2d_array_async = mock_gl_memcpy_async;
	ops->graphics_unmap = mock_graphics_unmap;
	ops->stream_synchronize = mock_gl_stream_sync;
	ops->ctx = st;
}

/* ------------------------------------------------------------------------- */
/* Mock CUDA host pinned-staging state                                       */
/* ------------------------------------------------------------------------- */

struct mock_gpu_array {
	uint8_t *bytes;
	size_t pitch;
	size_t total_rows;
};

struct mock_host_state {
	int alloc_calls;
	int alloc_wc_calls;
	int alloc_default_calls;
	int free_calls;
	int register_calls;
	int unregister_calls;
	int sync_memcpy_calls;
	int async_memcpy_calls;
	int stream_sync_calls;

	bool fail_wc_alloc;
	bool fail_all_alloc;
	int fail_register_at; /* 1-based */
	int register_seen;
	int fail_memcpy_at; /* 1-based */
	int memcpy_seen;

	void *registered_ptrs[NVENC_CUDA_MAX_PLANES];
	int registered_count;
	void *unregistered_ptrs[NVENC_CUDA_MAX_PLANES];
	int unregistered_count;

	void *active_pinned_buf;
	size_t active_pinned_size;
	void *last_stream;
};

static int mock_mem_host_alloc(void **pp, size_t bytesize, unsigned int flags, void *ctx)
{
	struct mock_host_state *st = ctx;
	st->alloc_calls++;
	if (flags == NVENC_CUDA_HOSTALLOC_WRITECOMBINED)
		st->alloc_wc_calls++;
	else if (flags == NVENC_CUDA_HOSTALLOC_DEFAULT)
		st->alloc_default_calls++;

	if (st->fail_all_alloc)
		return 2; /* CUDA_ERROR_OUT_OF_MEMORY */
	if (st->fail_wc_alloc && flags == NVENC_CUDA_HOSTALLOC_WRITECOMBINED)
		return 801; /* CUDA_ERROR_NOT_SUPPORTED */

	void *p = malloc(bytesize);
	assert_non_null(p);
	*pp = p;
	st->active_pinned_buf = p;
	st->active_pinned_size = bytesize;
	return 0;
}

static int mock_mem_free_host(void *p, void *ctx)
{
	struct mock_host_state *st = ctx;
	st->free_calls++;
	if (p == st->active_pinned_buf) {
		st->active_pinned_buf = NULL;
		st->active_pinned_size = 0;
	}
	free(p);
	return 0;
}

static int mock_mem_host_register(void *p, size_t bytesize, unsigned int flags, void *ctx)
{
	struct mock_host_state *st = ctx;
	(void)bytesize;
	(void)flags;
	st->register_calls++;
	st->register_seen++;
	if (st->fail_register_at && st->register_seen == st->fail_register_at)
		return 1;
	if (st->registered_count < (int)NVENC_CUDA_MAX_PLANES)
		st->registered_ptrs[st->registered_count++] = p;
	return 0;
}

static int mock_mem_host_unregister(void *p, void *ctx)
{
	struct mock_host_state *st = ctx;
	st->unregister_calls++;
	if (st->unregistered_count < (int)NVENC_CUDA_MAX_PLANES)
		st->unregistered_ptrs[st->unregistered_count++] = p;
	return 0;
}

static void copy_into_mock_gpu(struct mock_gpu_array *gpu, const void *src_host, size_t src_pitch, size_t dst_y,
			       size_t width_bytes, size_t height)
{
	if (!gpu || !gpu->bytes)
		return;
	const uint8_t *src = src_host;
	assert_true(dst_y + height <= gpu->total_rows);
	assert_true(width_bytes <= gpu->pitch);
	for (size_t row = 0; row < height; row++) {
		memcpy(gpu->bytes + (dst_y + row) * gpu->pitch, src + row * src_pitch, width_bytes);
	}
}

static int mock_host_memcpy_sync(const void *src_host, size_t src_pitch, void *dst_array, size_t dst_y,
				 size_t width_bytes, size_t height, void *ctx)
{
	struct mock_host_state *st = ctx;
	st->sync_memcpy_calls++;
	st->memcpy_seen++;
	if (st->fail_memcpy_at && st->memcpy_seen == st->fail_memcpy_at)
		return 700;
	copy_into_mock_gpu(dst_array, src_host, src_pitch, dst_y, width_bytes, height);
	return 0;
}

static int mock_host_memcpy_async(const void *src_host, size_t src_pitch, void *dst_array, size_t dst_y,
				  size_t width_bytes, size_t height, void *stream, void *ctx)
{
	struct mock_host_state *st = ctx;
	assert_non_null(stream);
	st->async_memcpy_calls++;
	st->memcpy_seen++;
	st->last_stream = stream;
	if (st->fail_memcpy_at && st->memcpy_seen == st->fail_memcpy_at)
		return 701;
	copy_into_mock_gpu(dst_array, src_host, src_pitch, dst_y, width_bytes, height);
	return 0;
}

static int mock_host_stream_sync(void *stream, void *ctx)
{
	struct mock_host_state *st = ctx;
	assert_non_null(stream);
	st->stream_sync_calls++;
	st->last_stream = stream;
	return 0;
}

static void init_mock_host(struct mock_host_state *st, struct nvenc_cuda_host_ops *ops)
{
	memset(st, 0, sizeof(*st));
	memset(ops, 0, sizeof(*ops));
	ops->mem_host_alloc = mock_mem_host_alloc;
	ops->mem_free_host = mock_mem_free_host;
	ops->mem_host_register = mock_mem_host_register;
	ops->mem_host_unregister = mock_mem_host_unregister;
	ops->memcpy2d_sync = mock_host_memcpy_sync;
	ops->memcpy2d_async = mock_host_memcpy_async;
	ops->stream_synchronize = mock_host_stream_sync;
	ops->ctx = st;
}

/* ------------------------------------------------------------------------- */
/* OpenGL -> CUDA async tests                                                */
/* ------------------------------------------------------------------------- */

static void test_gl_async_stream_ordering_outside_graphics_lock(void **state)
{
	(void)state;
	struct mock_gl_state st;
	struct nvenc_cuda_gl_ops ops;
	init_mock_gl(&st, &ops);

	int fake_stream = 1;
	int fake_dst = 2;
	bool used_async = false;

	int rc = nvenc_cuda_gl_copy_surface(1920, 1080, false, &fake_dst, &fake_stream, &ops, &used_async);
	assert_int_equal(rc, 0);
	assert_true(used_async);
	assert_false(st.in_graphics);
	assert_int_equal(st.enter_count, 1);
	assert_int_equal(st.leave_count, 1);
	assert_int_equal(st.map_count, 1);
	assert_int_equal(st.unmap_count, 1);
	assert_int_equal(st.sync_memcpy_count, 0);
	assert_int_equal(st.async_memcpy_count, 2);
	assert_int_equal(st.stream_sync_count, 1);
	assert_int_equal(st.stream_sync_in_graphics, 0);

	/* Exact event sequence: enter -> get_res -> map(stream) -> get_arr -> async(Y) ->
	 * get_arr -> async(UV) -> unmap(stream) -> leave -> stream_sync(stream) */
	assert_int_equal(st.event_count, 10);
	assert_int_equal(st.events[0].kind, EV_ENTER_GFX);
	assert_int_equal(st.events[1].kind, EV_GET_RES);
	assert_int_equal(st.events[2].kind, EV_MAP);
	assert_ptr_equal(st.events[2].stream, &fake_stream);
	assert_int_equal(st.events[3].kind, EV_GET_ARRAY);
	assert_int_equal(st.events[4].kind, EV_MEMCPY_ASYNC);
	assert_ptr_equal(st.events[4].stream, &fake_stream);
	assert_int_equal(st.events[4].dst_y, 0);
	assert_int_equal(st.events[4].width_bytes, 1920);
	assert_int_equal(st.events[4].height, 1080);
	assert_int_equal(st.events[5].kind, EV_GET_ARRAY);
	assert_int_equal(st.events[6].kind, EV_MEMCPY_ASYNC);
	assert_ptr_equal(st.events[6].stream, &fake_stream);
	assert_int_equal(st.events[6].dst_y, 1080);
	assert_int_equal(st.events[6].width_bytes, 1920);
	assert_int_equal(st.events[6].height, 540);
	assert_int_equal(st.events[7].kind, EV_UNMAP);
	assert_ptr_equal(st.events[7].stream, &fake_stream);
	assert_int_equal(st.events[8].kind, EV_LEAVE_GFX);
	assert_int_equal(st.events[9].kind, EV_STREAM_SYNC);
	assert_ptr_equal(st.events[9].stream, &fake_stream);
	assert_false(st.events[9].in_graphics);

	/* P010 doubles width_bytes to width * 2. */
	init_mock_gl(&st, &ops);
	rc = nvenc_cuda_gl_copy_surface(1920, 1080, true, &fake_dst, &fake_stream, &ops, &used_async);
	assert_int_equal(rc, 0);
	assert_true(used_async);
	assert_int_equal(st.events[4].width_bytes, 3840);
	assert_int_equal(st.events[6].width_bytes, 3840);
}

static void test_gl_sync_fallback_when_stream_or_async_unavailable(void **state)
{
	(void)state;
	struct mock_gl_state st;
	struct nvenc_cuda_gl_ops ops;
	int fake_stream = 1;
	int fake_dst = 2;
	bool used_async = true;

	/* Case 1: NULL stream -> sync fallback */
	init_mock_gl(&st, &ops);
	int rc = nvenc_cuda_gl_copy_surface(1280, 720, false, &fake_dst, NULL, &ops, &used_async);
	assert_int_equal(rc, 0);
	assert_false(used_async);
	assert_int_equal(st.sync_memcpy_count, 2);
	assert_int_equal(st.async_memcpy_count, 0);
	assert_int_equal(st.stream_sync_count, 0);
	assert_null(st.events[2].stream); /* map on stream 0 */
	assert_null(st.events[7].stream); /* unmap on stream 0 */

	/* Case 2: memcpy2d_array_async == NULL -> sync fallback */
	init_mock_gl(&st, &ops);
	ops.memcpy2d_array_async = NULL;
	rc = nvenc_cuda_gl_copy_surface(1280, 720, false, &fake_dst, &fake_stream, &ops, &used_async);
	assert_int_equal(rc, 0);
	assert_false(used_async);
	assert_int_equal(st.sync_memcpy_count, 2);
	assert_int_equal(st.async_memcpy_count, 0);
	assert_int_equal(st.stream_sync_count, 0);

	/* Case 3: stream_synchronize == NULL -> sync fallback (never leave unsynced!) */
	init_mock_gl(&st, &ops);
	ops.stream_synchronize = NULL;
	rc = nvenc_cuda_gl_copy_surface(1280, 720, false, &fake_dst, &fake_stream, &ops, &used_async);
	assert_int_equal(rc, 0);
	assert_false(used_async);
	assert_int_equal(st.sync_memcpy_count, 2);
	assert_int_equal(st.async_memcpy_count, 0);
}

static void test_gl_error_paths_always_unmap_and_leave_graphics(void **state)
{
	(void)state;
	struct mock_gl_state st;
	struct nvenc_cuda_gl_ops ops;
	int fake_stream = 1;
	int fake_dst = 2;

	/* Fail on map: must leave graphics and NOT call unmap or stream sync. */
	init_mock_gl(&st, &ops);
	st.fail_map = 99;
	int rc = nvenc_cuda_gl_copy_surface(640, 360, false, &fake_dst, &fake_stream, &ops, NULL);
	assert_int_equal(rc, 99);
	assert_false(st.in_graphics);
	assert_int_equal(st.leave_count, 1);
	assert_int_equal(st.unmap_count, 0);
	assert_int_equal(st.stream_sync_count, 0);

	/* Fail on UV async copy: must unmap inside graphics, leave graphics, and drain Y copy via sync outside lock. */
	init_mock_gl(&st, &ops);
	st.fail_memcpy_at = 2;
	rc = nvenc_cuda_gl_copy_surface(640, 360, false, &fake_dst, &fake_stream, &ops, NULL);
	assert_int_equal(rc, 701);
	assert_false(st.in_graphics);
	assert_int_equal(st.leave_count, 1);
	assert_int_equal(st.unmap_count, 1);
	assert_int_equal(st.stream_sync_count, 1);
	assert_int_equal(st.stream_sync_in_graphics, 0);
}

/* ------------------------------------------------------------------------- */
/* CUDA pinned host staging pool tests                                       */
/* ------------------------------------------------------------------------- */

static void test_cuda_staging_pool_1000_frames_zero_register(void **state)
{
	(void)state;
	struct mock_host_state st;
	struct nvenc_cuda_host_ops ops;
	init_mock_host(&st, &ops);

	struct nvenc_cuda_staging_pool pool;
	nvenc_cuda_staging_init(&pool);

	const uint32_t w = 64;
	const uint32_t h = 32;
	uint8_t y_plane[64 * 32];
	uint8_t uv_plane[64 * 16];
	memset(y_plane, 0x3A, sizeof(y_plane));
	memset(uv_plane, 0xC5, sizeof(uv_plane));

	uint8_t *planes[NVENC_CUDA_MAX_PLANES] = {y_plane, uv_plane, NULL};
	uint32_t linesizes[NVENC_CUDA_MAX_PLANES] = {w, w, 0};
	int fake_stream = 1;

	for (int f = 0; f < 1000; f++) {
		bool used_pinned = false;
		bool used_async = false;
		int rc = nvenc_cuda_upload_frame(&pool, NVENC_CUDA_FMT_NV12, w, h, planes, linesizes, NULL,
						 &fake_stream, &ops, &used_pinned, &used_async);
		assert_int_equal(rc, 0);
		assert_true(used_pinned);
		assert_true(used_async);
	}

	assert_int_equal(st.alloc_calls, 1);
	assert_int_equal(st.alloc_wc_calls, 1);
	assert_int_equal(st.alloc_default_calls, 0);
	assert_int_equal(st.register_calls, 0);
	assert_int_equal(st.unregister_calls, 0);
	assert_int_equal(st.async_memcpy_calls, 2000);
	assert_int_equal(st.sync_memcpy_calls, 0);
	assert_int_equal(st.stream_sync_calls, 1000);
	assert_int_equal(st.free_calls, 0);

	nvenc_cuda_staging_free(&pool, &ops);
	assert_int_equal(st.free_calls, 1);
	assert_null(pool.buf);
	assert_int_equal(pool.capacity, 0);

	/* Second free is a safe no-op. */
	nvenc_cuda_staging_free(&pool, &ops);
	assert_int_equal(st.free_calls, 1);
}

static void verify_format_exact_bytes(enum nvenc_cuda_format fmt, uint32_t w, uint32_t h, uint32_t stride_pad)
{
	struct mock_host_state st;
	struct nvenc_cuda_host_ops ops;
	init_mock_host(&st, &ops);

	struct nvenc_cuda_staging_pool pool;
	nvenc_cuda_staging_init(&pool);

	struct nvenc_cuda_frame_layout layout;
	assert_true(nvenc_cuda_compute_layout(fmt, w, h, &layout));

	size_t max_row_bytes = 0;
	size_t total_rows = 0;
	uint8_t *src_planes[NVENC_CUDA_MAX_PLANES] = {NULL, NULL, NULL};
	uint32_t linesizes[NVENC_CUDA_MAX_PLANES] = {0, 0, 0};

	for (uint32_t p = 0; p < layout.plane_count; p++) {
		assert_int_equal(layout.planes[p].offset % NVENC_CUDA_PLANE_ALIGN, 0);
		const size_t wb = layout.planes[p].width_bytes;
		const size_t ph = layout.planes[p].height;
		const size_t ls = wb + stride_pad;
		linesizes[p] = (uint32_t)ls;
		src_planes[p] = malloc(ls * ph);
		assert_non_null(src_planes[p]);
		memset(src_planes[p], 0xEE, ls * ph);
		for (size_t r = 0; r < ph; r++) {
			for (size_t c = 0; c < wb; c++) {
				src_planes[p][r * ls + c] = (uint8_t)(((p + 1u) * 53u + r * 17u + c * 7u) & 0xFFu);
			}
		}
		if (wb > max_row_bytes)
			max_row_bytes = wb;
		if (layout.planes[p].dst_y + ph > total_rows)
			total_rows = layout.planes[p].dst_y + ph;
	}

	struct mock_gpu_array gpu = {
		.bytes = calloc(total_rows, max_row_bytes),
		.pitch = max_row_bytes,
		.total_rows = total_rows,
	};
	assert_non_null(gpu.bytes);

	int fake_stream = 1;
	bool used_pinned = false;
	bool used_async = false;
	int rc = nvenc_cuda_upload_frame(&pool, fmt, w, h, src_planes, linesizes, &gpu, &fake_stream, &ops,
					 &used_pinned, &used_async);
	assert_int_equal(rc, 0);
	assert_true(used_pinned);
	assert_true(used_async);
	assert_int_equal(st.register_calls, 0);
	assert_int_equal(st.async_memcpy_calls, (int)layout.plane_count);

	/* Verify every single pixel byte matches source and no padding bytes leaked. */
	for (uint32_t p = 0; p < layout.plane_count; p++) {
		const size_t wb = layout.planes[p].width_bytes;
		const size_t ph = layout.planes[p].height;
		const size_t dst_y = layout.planes[p].dst_y;
		for (size_t r = 0; r < ph; r++) {
			const uint8_t *expected = src_planes[p] + r * linesizes[p];
			const uint8_t *actual = gpu.bytes + (dst_y + r) * gpu.pitch;
			assert_memory_equal(actual, expected, wb);
		}
	}

	nvenc_cuda_staging_free(&pool, &ops);
	free(gpu.bytes);
	for (uint32_t p = 0; p < layout.plane_count; p++)
		free(src_planes[p]);
}

static void test_cuda_staging_exact_byte_copies_all_formats(void **state)
{
	(void)state;
	/* Contiguous (stride_pad = 0) and padded (stride_pad = 32) for every format. */
	verify_format_exact_bytes(NVENC_CUDA_FMT_NV12, 32, 16, 0);
	verify_format_exact_bytes(NVENC_CUDA_FMT_NV12, 32, 16, 32);
	verify_format_exact_bytes(NVENC_CUDA_FMT_P010, 32, 16, 0);
	verify_format_exact_bytes(NVENC_CUDA_FMT_P010, 32, 16, 24);
	verify_format_exact_bytes(NVENC_CUDA_FMT_I420, 32, 16, 0);
	verify_format_exact_bytes(NVENC_CUDA_FMT_I420, 32, 16, 16);
	verify_format_exact_bytes(NVENC_CUDA_FMT_I444, 32, 16, 0);
	verify_format_exact_bytes(NVENC_CUDA_FMT_I444, 32, 16, 48);
}

static void test_cuda_staging_resize_and_shrink(void **state)
{
	(void)state;
	struct mock_host_state st;
	struct nvenc_cuda_host_ops ops;
	init_mock_host(&st, &ops);

	struct nvenc_cuda_staging_pool pool;
	nvenc_cuda_staging_init(&pool);

	/* 720p -> first alloc */
	uint8_t *b1 = nvenc_cuda_staging_acquire(&pool, 1280u * 720u * 3u / 2u, &ops);
	assert_non_null(b1);
	assert_int_equal(st.alloc_calls, 1);
	assert_int_equal(st.free_calls, 0);

	/* Same size -> reuse */
	uint8_t *b1_again = nvenc_cuda_staging_acquire(&pool, 1280u * 720u * 3u / 2u, &ops);
	assert_ptr_equal(b1_again, b1);
	assert_int_equal(st.alloc_calls, 1);
	assert_int_equal(st.free_calls, 0);

	/* Grow to 1080p -> free old + alloc new */
	uint8_t *b2 = nvenc_cuda_staging_acquire(&pool, 1920u * 1080u * 3u / 2u, &ops);
	assert_non_null(b2);
	assert_int_equal(st.alloc_calls, 2);
	assert_int_equal(st.free_calls, 1);

	/* Grow to 4K -> free old + alloc new */
	uint8_t *b3 = nvenc_cuda_staging_acquire(&pool, 3840u * 2160u * 3u / 2u, &ops);
	assert_non_null(b3);
	assert_int_equal(st.alloc_calls, 3);
	assert_int_equal(st.free_calls, 2);

	/* Shrink back to 720p -> reuse existing 4K buffer, zero realloc thrash */
	uint8_t *b_shrink = nvenc_cuda_staging_acquire(&pool, 1280u * 720u * 3u / 2u, &ops);
	assert_ptr_equal(b_shrink, b3);
	assert_int_equal(st.alloc_calls, 3);
	assert_int_equal(st.free_calls, 2);

	nvenc_cuda_staging_free(&pool, &ops);
	assert_int_equal(st.free_calls, 3);
}

static void test_cuda_staging_wc_fallback_and_alloc_failure_fallback(void **state)
{
	(void)state;
	struct mock_host_state st;
	struct nvenc_cuda_host_ops ops;
	struct nvenc_cuda_staging_pool pool;

	/* 1. WRITECOMBINED unsupported -> falls back to flags=0 and caches wc_unsupported. */
	init_mock_host(&st, &ops);
	st.fail_wc_alloc = true;
	nvenc_cuda_staging_init(&pool);

	uint8_t *p1 = nvenc_cuda_staging_acquire(&pool, 4096, &ops);
	assert_non_null(p1);
	assert_int_equal(st.alloc_wc_calls, 1);
	assert_int_equal(st.alloc_default_calls, 1);
	assert_true(pool.wc_unsupported);

	/* Growth skips WRITECOMBINED and goes straight to flags=0. */
	uint8_t *p2 = nvenc_cuda_staging_acquire(&pool, 8192, &ops);
	assert_non_null(p2);
	assert_int_equal(st.alloc_wc_calls, 1);
	assert_int_equal(st.alloc_default_calls, 2);
	nvenc_cuda_staging_free(&pool, &ops);

	/* 2. Total cuMemHostAlloc failure -> falls back cleanly to cuMemHostRegister + sync copy. */
	init_mock_host(&st, &ops);
	st.fail_all_alloc = true;
	nvenc_cuda_staging_init(&pool);

	uint8_t y[16 * 8];
	uint8_t uv[16 * 4];
	memset(y, 0x55, sizeof(y));
	memset(uv, 0xAA, sizeof(uv));
	uint8_t *planes[NVENC_CUDA_MAX_PLANES] = {y, uv, NULL};
	uint32_t linesizes[NVENC_CUDA_MAX_PLANES] = {16, 16, 0};
	uint8_t gpu_buf[16 * 12];
	memset(gpu_buf, 0, sizeof(gpu_buf));
	struct mock_gpu_array gpu = {.bytes = gpu_buf, .pitch = 16, .total_rows = 12};

	int fake_stream = 1;
	bool used_pinned = true;
	bool used_async = true;
	int rc = nvenc_cuda_upload_frame(&pool, NVENC_CUDA_FMT_NV12, 16, 8, planes, linesizes, &gpu, &fake_stream, &ops,
					 &used_pinned, &used_async);
	assert_int_equal(rc, 0);
	assert_false(used_pinned);
	assert_false(used_async);
	assert_int_equal(st.register_calls, 2);
	assert_int_equal(st.unregister_calls, 2);
	assert_int_equal(st.sync_memcpy_calls, 2);
	assert_memory_equal(gpu_buf, y, sizeof(y));
	assert_memory_equal(gpu_buf + sizeof(y), uv, sizeof(uv));

	/* 3. Partial register failure on I444 plane 2 -> only unregisters planes 0 & 1. */
	init_mock_host(&st, &ops);
	st.fail_all_alloc = true;
	st.fail_register_at = 3;
	nvenc_cuda_staging_init(&pool);
	uint8_t p_y[16 * 8], p_u[16 * 8], p_v[16 * 8];
	uint8_t *i444_planes[NVENC_CUDA_MAX_PLANES] = {p_y, p_u, p_v};
	uint32_t i444_ls[NVENC_CUDA_MAX_PLANES] = {16, 16, 16};
	rc = nvenc_cuda_upload_frame(&pool, NVENC_CUDA_FMT_I444, 16, 8, i444_planes, i444_ls, NULL, &fake_stream, &ops,
				     NULL, NULL);
	assert_int_equal(rc, 1);
	assert_int_equal(st.register_calls, 3);
	assert_int_equal(st.unregister_calls, 2);
	assert_ptr_equal(st.unregistered_ptrs[0], p_y);
	assert_ptr_equal(st.unregistered_ptrs[1], p_u);

	/* 4. Pinned buffer with NULL stream -> still uses pinned staging + sync memcpy (0 register calls). */
	init_mock_host(&st, &ops);
	nvenc_cuda_staging_init(&pool);
	used_pinned = false;
	used_async = true;
	rc = nvenc_cuda_upload_frame(&pool, NVENC_CUDA_FMT_NV12, 16, 8, planes, linesizes, &gpu, NULL, &ops,
				     &used_pinned, &used_async);
	assert_int_equal(rc, 0);
	assert_true(used_pinned);
	assert_false(used_async);
	assert_int_equal(st.alloc_calls, 1);
	assert_int_equal(st.register_calls, 0);
	assert_int_equal(st.sync_memcpy_calls, 2);
	assert_int_equal(st.async_memcpy_calls, 0);
	nvenc_cuda_staging_free(&pool, &ops);
}

static void test_cuda_layout_rejects_invalid_and_overflow(void **state)
{
	(void)state;
	struct nvenc_cuda_frame_layout layout;

	assert_false(nvenc_cuda_compute_layout(NVENC_CUDA_FMT_NV12, 0, 1080, &layout));
	assert_false(nvenc_cuda_compute_layout(NVENC_CUDA_FMT_NV12, 1920, 0, &layout));
	assert_false(nvenc_cuda_compute_layout(NVENC_CUDA_FMT_NV12, 1920, 1081, &layout));
	assert_false(nvenc_cuda_compute_layout(NVENC_CUDA_FMT_P010, 1920, 1, &layout));
	assert_false(nvenc_cuda_compute_layout(NVENC_CUDA_FMT_I420, 1921, 1080, &layout));
	assert_false(nvenc_cuda_compute_layout(NVENC_CUDA_FMT_NV12, 1920, 1080, NULL));

	/* Undersized linesize and NULL plane rejected without calling CUDA ops. */
	struct mock_host_state st;
	struct nvenc_cuda_host_ops ops;
	init_mock_host(&st, &ops);
	struct nvenc_cuda_staging_pool pool;
	nvenc_cuda_staging_init(&pool);

	uint8_t dummy[64];
	uint8_t *bad_planes[NVENC_CUDA_MAX_PLANES] = {dummy, NULL, NULL};
	uint32_t bad_ls[NVENC_CUDA_MAX_PLANES] = {16, 16, 0};
	assert_int_not_equal(nvenc_cuda_upload_frame(&pool, NVENC_CUDA_FMT_NV12, 16, 8, bad_planes, bad_ls, NULL, NULL,
						     &ops, NULL, NULL),
			     0);
	assert_int_equal(st.alloc_calls, 0);
	assert_int_equal(st.register_calls, 0);

	uint8_t *short_planes[NVENC_CUDA_MAX_PLANES] = {dummy, dummy, NULL};
	uint32_t short_ls[NVENC_CUDA_MAX_PLANES] = {15, 16, 0};
	assert_int_not_equal(nvenc_cuda_upload_frame(&pool, NVENC_CUDA_FMT_NV12, 16, 8, short_planes, short_ls, NULL,
						     NULL, &ops, NULL, NULL),
			     0);
	assert_int_equal(st.alloc_calls, 0);
	assert_int_equal(st.register_calls, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_gl_async_stream_ordering_outside_graphics_lock),
		cmocka_unit_test(test_gl_sync_fallback_when_stream_or_async_unavailable),
		cmocka_unit_test(test_gl_error_paths_always_unmap_and_leave_graphics),
		cmocka_unit_test(test_cuda_staging_pool_1000_frames_zero_register),
		cmocka_unit_test(test_cuda_staging_exact_byte_copies_all_formats),
		cmocka_unit_test(test_cuda_staging_resize_and_shrink),
		cmocka_unit_test(test_cuda_staging_wc_fallback_and_alloc_failure_fallback),
		cmocka_unit_test(test_cuda_layout_rejects_invalid_and_overflow),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
