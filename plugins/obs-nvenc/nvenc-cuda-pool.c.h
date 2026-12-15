#include "plugins/obs-nvenc/build/obs-nvenc-cuda-pool.pch.h"

static bool align_up_size(size_t value, size_t align, size_t *out)
{
	if (align == 0 || (align & (align - 1)) != 0)
		return false;
	const size_t mask = align - 1;
	if (value > SIZE_MAX - mask)
		return false;
	*out = (value + mask) & ~mask;
	return true;
}

static bool mul_size(size_t a, size_t b, size_t *out)
{
	if (a != 0 && b > SIZE_MAX / a)
		return false;
	*out = a * b;
	return true;
}

static bool add_size(size_t a, size_t b, size_t *out)
{
	if (a > SIZE_MAX - b)
		return false;
	*out = a + b;
	return true;
}

bool nvenc_cuda_compute_layout(enum nvenc_cuda_format fmt, uint32_t width, uint32_t height,
			       struct nvenc_cuda_frame_layout *out)
{
	if (!out || width == 0 || height == 0)
		return false;

	memset(out, 0, sizeof(*out));
	const size_t w = width;
	const size_t h = height;

	switch (fmt) {
	case NVENC_CUDA_FMT_NV12:
		if (h < 2 || (h & 1u) != 0)
			return false;
		out->plane_count = 2;
		out->planes[0].width_bytes = w;
		out->planes[0].height = h;
		out->planes[0].dst_y = 0;
		out->planes[1].width_bytes = w;
		out->planes[1].height = h / 2;
		out->planes[1].dst_y = h;
		break;
	case NVENC_CUDA_FMT_P010: {
		if (h < 2 || (h & 1u) != 0)
			return false;
		size_t row_bytes = 0;
		if (!mul_size(w, 2, &row_bytes))
			return false;
		out->plane_count = 2;
		out->planes[0].width_bytes = row_bytes;
		out->planes[0].height = h;
		out->planes[0].dst_y = 0;
		out->planes[1].width_bytes = row_bytes;
		out->planes[1].height = h / 2;
		out->planes[1].dst_y = h;
		break;
	}
	case NVENC_CUDA_FMT_I420:
		if (w < 2 || h < 2 || (w & 1u) != 0 || (h & 1u) != 0)
			return false;
		out->plane_count = 3;
		out->planes[0].width_bytes = w;
		out->planes[0].height = h;
		out->planes[0].dst_y = 0;
		out->planes[1].width_bytes = w / 2;
		out->planes[1].height = h / 2;
		out->planes[1].dst_y = h;
		out->planes[2].width_bytes = w / 2;
		out->planes[2].height = h / 2;
		out->planes[2].dst_y = h + h / 2;
		break;
	case NVENC_CUDA_FMT_I444:
		out->plane_count = 3;
		out->planes[0].width_bytes = w;
		out->planes[0].height = h;
		out->planes[0].dst_y = 0;
		out->planes[1].width_bytes = w;
		out->planes[1].height = h;
		out->planes[1].dst_y = h;
		out->planes[2].width_bytes = w;
		out->planes[2].height = h;
		out->planes[2].dst_y = h * 2;
		break;
	default:
		return false;
	}

	size_t total = 0;
	for (uint32_t i = 0; i < out->plane_count; i++) {
		size_t aligned = 0;
		size_t plane_bytes = 0;
		if (!align_up_size(total, NVENC_CUDA_PLANE_ALIGN, &aligned))
			return false;
		if (!mul_size(out->planes[i].width_bytes, out->planes[i].height, &plane_bytes))
			return false;
		out->planes[i].offset = aligned;
		if (!add_size(aligned, plane_bytes, &total))
			return false;
	}

	out->total_bytes = total;
	return true;
}

void nvenc_cuda_staging_init(struct nvenc_cuda_staging_pool *pool)
{
	if (pool)
		memset(pool, 0, sizeof(*pool));
}

/* RED baseline stub: unpooled host registration and synchronous stream-0 GL copy. */
uint8_t *nvenc_cuda_staging_acquire(struct nvenc_cuda_staging_pool *pool, size_t required_bytes,
				    const struct nvenc_cuda_host_ops *ops)
{
	(void)pool;
	(void)required_bytes;
	(void)ops;
	return NULL;
}

void nvenc_cuda_staging_free(struct nvenc_cuda_staging_pool *pool, const struct nvenc_cuda_host_ops *ops)
{
	(void)pool;
	(void)ops;
}

int nvenc_cuda_upload_frame(struct nvenc_cuda_staging_pool *pool, enum nvenc_cuda_format fmt, uint32_t width,
			    uint32_t height, uint8_t *const plane_data[NVENC_CUDA_MAX_PLANES],
			    const uint32_t plane_linesize[NVENC_CUDA_MAX_PLANES], void *dst_array, void *stream,
			    const struct nvenc_cuda_host_ops *ops, bool *used_pinned_out, bool *used_async_out)
{
	(void)pool;
	(void)stream;
	if (used_pinned_out)
		*used_pinned_out = false;
	if (used_async_out)
		*used_async_out = false;
	if (!ops || !plane_data || !plane_linesize || !ops->mem_host_register || !ops->mem_host_unregister ||
	    !ops->memcpy2d_sync)
		return -1;

	struct nvenc_cuda_frame_layout layout;
	if (!nvenc_cuda_compute_layout(fmt, width, height, &layout))
		return -1;

	for (uint32_t i = 0; i < layout.plane_count; i++) {
		if (!plane_data[i] || plane_linesize[i] < layout.planes[i].width_bytes)
			return -1;
	}

	int rc = 0;
	uint32_t registered = 0;
	for (uint32_t i = 0; i < layout.plane_count; i++) {
		size_t reg_bytes = 0;
		if (!mul_size(plane_linesize[i], layout.planes[i].height, &reg_bytes)) {
			rc = -1;
			goto unregister;
		}
		rc = ops->mem_host_register(plane_data[i], reg_bytes, 0, ops->ctx);
		if (rc != 0)
			goto unregister;
		registered++;
	}

	for (uint32_t i = 0; i < layout.plane_count; i++) {
		rc = ops->memcpy2d_sync(plane_data[i], plane_linesize[i], dst_array, layout.planes[i].dst_y,
					layout.planes[i].width_bytes, layout.planes[i].height, ops->ctx);
		if (rc != 0)
			goto unregister;
	}

unregister:
	for (uint32_t i = 0; i < registered; i++)
		ops->mem_host_unregister(plane_data[i], ops->ctx);
	return rc;
}

int nvenc_cuda_gl_copy_surface(uint32_t width, uint32_t height, bool p010, void *dst_array, void *stream,
			       const struct nvenc_cuda_gl_ops *ops, bool *used_async_out)
{
	(void)stream;
	if (used_async_out)
		*used_async_out = false;
	if (!ops || width == 0 || height < 2 || (height & 1u) != 0 || !ops->enter_graphics || !ops->leave_graphics ||
	    !ops->get_resources || !ops->graphics_map || !ops->graphics_get_mapped_array || !ops->memcpy2d_array_sync ||
	    !ops->graphics_unmap)
		return -1;

	size_t width_bytes = 0;
	if (!mul_size(width, p010 ? 2u : 1u, &width_bytes))
		return -1;

	ops->enter_graphics(ops->ctx);

	void *res[2] = {NULL, NULL};
	int rc = ops->get_resources(res, ops->ctx);
	if (rc == 0) {
		rc = ops->graphics_map(2u, res, NULL, ops->ctx);
		if (rc == 0) {
			void *mapped = NULL;
			rc = ops->graphics_get_mapped_array(&mapped, res[0], ops->ctx);
			if (rc == 0)
				rc = ops->memcpy2d_array_sync(mapped, dst_array, 0, width_bytes, height, ops->ctx);
			if (rc == 0) {
				rc = ops->graphics_get_mapped_array(&mapped, res[1], ops->ctx);
				if (rc == 0)
					rc = ops->memcpy2d_array_sync(mapped, dst_array, height, width_bytes,
								      height / 2u, ops->ctx);
			}
			int unmap_rc = ops->graphics_unmap(2u, res, NULL, ops->ctx);
			if (rc == 0)
				rc = unmap_rc;
		}
	}

	ops->leave_graphics(ops->ctx);
	return rc;
}
