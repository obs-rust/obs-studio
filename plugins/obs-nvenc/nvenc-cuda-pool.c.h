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

void nvenc_cuda_staging_free(struct nvenc_cuda_staging_pool *pool, const struct nvenc_cuda_host_ops *ops)
{
	if (!pool)
		return;
	if (pool->buf && ops && ops->mem_free_host)
		ops->mem_free_host(pool->buf, ops->ctx);
	pool->buf = NULL;
	pool->capacity = 0;
	pool->alloc_flags = 0;
}

uint8_t *nvenc_cuda_staging_acquire(struct nvenc_cuda_staging_pool *pool, size_t required_bytes,
				    const struct nvenc_cuda_host_ops *ops)
{
	if (!pool || required_bytes == 0 || !ops || !ops->mem_host_alloc || !ops->mem_free_host)
		return NULL;

	if (pool->buf && pool->capacity >= required_bytes)
		return pool->buf;

	if (pool->buf)
		nvenc_cuda_staging_free(pool, ops);

	void *ptr = NULL;
	unsigned int flags = pool->wc_unsupported ? NVENC_CUDA_HOSTALLOC_DEFAULT : NVENC_CUDA_HOSTALLOC_WRITECOMBINED;

	int rc = ops->mem_host_alloc(&ptr, required_bytes, flags, ops->ctx);
	if (rc != 0 && flags == NVENC_CUDA_HOSTALLOC_WRITECOMBINED) {
		rc = ops->mem_host_alloc(&ptr, required_bytes, NVENC_CUDA_HOSTALLOC_DEFAULT, ops->ctx);
		if (rc == 0 && ptr != NULL) {
			pool->wc_unsupported = true;
			flags = NVENC_CUDA_HOSTALLOC_DEFAULT;
		}
	}

	if (rc != 0 || ptr == NULL)
		return NULL;

	pool->buf = (uint8_t *)ptr;
	pool->capacity = required_bytes;
	pool->alloc_flags = flags;
	return pool->buf;
}

static void pack_plane(uint8_t *dst, const uint8_t *src, size_t src_linesize, size_t width_bytes, size_t height)
{
	if (src_linesize == width_bytes) {
		memcpy(dst, src, width_bytes * height);
		return;
	}
	for (size_t row = 0; row < height; row++) {
		memcpy(dst + row * width_bytes, src + row * src_linesize, width_bytes);
	}
}

int nvenc_cuda_upload_frame(struct nvenc_cuda_staging_pool *pool, enum nvenc_cuda_format fmt, uint32_t width,
			    uint32_t height, uint8_t *const plane_data[NVENC_CUDA_MAX_PLANES],
			    const uint32_t plane_linesize[NVENC_CUDA_MAX_PLANES], void *dst_array, void *stream,
			    const struct nvenc_cuda_host_ops *ops, bool *used_pinned_out, bool *used_async_out)
{
	if (used_pinned_out)
		*used_pinned_out = false;
	if (used_async_out)
		*used_async_out = false;
	if (!ops || !plane_data || !plane_linesize)
		return -1;

	struct nvenc_cuda_frame_layout layout;
	if (!nvenc_cuda_compute_layout(fmt, width, height, &layout))
		return -1;

	for (uint32_t i = 0; i < layout.plane_count; i++) {
		if (!plane_data[i] || plane_linesize[i] < layout.planes[i].width_bytes)
			return -1;
	}

	const bool can_async = (stream != NULL && ops->memcpy2d_async != NULL && ops->stream_synchronize != NULL);
	uint8_t *staging = pool ? nvenc_cuda_staging_acquire(pool, layout.total_bytes, ops) : NULL;

	if (staging != NULL && (can_async || ops->memcpy2d_sync != NULL)) {
		for (uint32_t i = 0; i < layout.plane_count; i++) {
			const struct nvenc_cuda_plane_desc *p = &layout.planes[i];
			pack_plane(staging + p->offset, plane_data[i], plane_linesize[i], p->width_bytes, p->height);
		}

		int rc = 0;
		bool queued_async = false;
		for (uint32_t i = 0; i < layout.plane_count; i++) {
			const struct nvenc_cuda_plane_desc *p = &layout.planes[i];
			if (can_async) {
				rc = ops->memcpy2d_async(staging + p->offset, p->width_bytes, dst_array, p->dst_y,
							 p->width_bytes, p->height, stream, ops->ctx);
				if (rc == 0)
					queued_async = true;
			} else {
				rc = ops->memcpy2d_sync(staging + p->offset, p->width_bytes, dst_array, p->dst_y,
							p->width_bytes, p->height, ops->ctx);
			}
			if (rc != 0)
				break;
		}

		if (can_async && queued_async) {
			int sync_rc = ops->stream_synchronize(stream, ops->ctx);
			if (rc == 0)
				rc = sync_rc;
		}

		if (used_pinned_out)
			*used_pinned_out = true;
		if (used_async_out)
			*used_async_out = can_async;
		return rc;
	}

	/* Fallback path: legacy per-frame cuMemHostRegister -> cuMemcpy2D -> cuMemHostUnregister. */
	if (!ops->mem_host_register || !ops->mem_host_unregister || !ops->memcpy2d_sync)
		return -1;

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
	if (used_async_out)
		*used_async_out = false;
	if (!ops || width == 0 || height < 2 || (height & 1u) != 0 || !ops->enter_graphics || !ops->leave_graphics ||
	    !ops->get_resources || !ops->graphics_map || !ops->graphics_get_mapped_array || !ops->graphics_unmap)
		return -1;

	const bool can_async = (stream != NULL && ops->memcpy2d_array_async != NULL && ops->stream_synchronize != NULL);
	if (!can_async && !ops->memcpy2d_array_sync)
		return -1;

	size_t width_bytes = 0;
	if (!mul_size(width, p010 ? 2u : 1u, &width_bytes))
		return -1;

	void *active_stream = can_async ? stream : NULL;
	bool mapped = false;
	bool queued_async = false;

	ops->enter_graphics(ops->ctx);

	void *res[2] = {NULL, NULL};
	int rc = ops->get_resources(res, ops->ctx);
	if (rc == 0) {
		rc = ops->graphics_map(2u, res, active_stream, ops->ctx);
		if (rc == 0) {
			mapped = true;
			void *mapped_arr = NULL;

			/* Y plane */
			rc = ops->graphics_get_mapped_array(&mapped_arr, res[0], ops->ctx);
			if (rc == 0) {
				if (can_async) {
					rc = ops->memcpy2d_array_async(mapped_arr, dst_array, 0, width_bytes, height,
								       active_stream, ops->ctx);
					if (rc == 0)
						queued_async = true;
				} else {
					rc = ops->memcpy2d_array_sync(mapped_arr, dst_array, 0, width_bytes, height,
								      ops->ctx);
				}
			}

			/* UV plane */
			if (rc == 0) {
				rc = ops->graphics_get_mapped_array(&mapped_arr, res[1], ops->ctx);
				if (rc == 0) {
					if (can_async) {
						rc = ops->memcpy2d_array_async(mapped_arr, dst_array, height,
									       width_bytes, height / 2u, active_stream,
									       ops->ctx);
					} else {
						rc = ops->memcpy2d_array_sync(mapped_arr, dst_array, height,
									      width_bytes, height / 2u, ops->ctx);
					}
				}
			}

			int unmap_rc = ops->graphics_unmap(2u, res, active_stream, ops->ctx);
			if (rc == 0)
				rc = unmap_rc;
		}
	}

	ops->leave_graphics(ops->ctx);

	/* Synchronize outside obs_enter_graphics() so GPU DMA never stalls the render lock. */
	if (can_async && mapped && (rc == 0 || queued_async)) {
		int sync_rc = ops->stream_synchronize(active_stream, ops->ctx);
		if (rc == 0)
			rc = sync_rc;
	}

	if (used_async_out)
		*used_async_out = can_async;
	return rc;
}
