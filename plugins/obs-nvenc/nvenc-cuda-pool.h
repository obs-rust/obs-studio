#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Pure-C CUDA async stream & pinned host staging pool helpers for obs-nvenc
 * (#6572). Kept free of ffnvcodec, GL and libobs headers so cmocka tests can
 * exercise stream ordering, graphics-lock release, pinned staging reuse,
 * resize, teardown and sync fallback without a physical NVIDIA GPU. */

#define NVENC_CUDA_MAX_PLANES 3u
#define NVENC_CUDA_PLANE_ALIGN 64u

/* Mirror of CUDA CU_MEMHOSTALLOC_WRITECOMBINED (0x04) without pulling in
 * CUDA headers. */
#define NVENC_CUDA_HOSTALLOC_DEFAULT 0u
#define NVENC_CUDA_HOSTALLOC_WRITECOMBINED 0x04u

enum nvenc_cuda_format {
	NVENC_CUDA_FMT_NV12 = 0,
	NVENC_CUDA_FMT_P010 = 1,
	NVENC_CUDA_FMT_I420 = 2,
	NVENC_CUDA_FMT_I444 = 3,
};

struct nvenc_cuda_plane_desc {
	size_t width_bytes;
	size_t height;
	size_t dst_y;
	size_t offset; /* NVENC_CUDA_PLANE_ALIGN-byte aligned offset in staging buffer */
};

struct nvenc_cuda_frame_layout {
	uint32_t plane_count;
	size_t total_bytes;
	struct nvenc_cuda_plane_desc planes[NVENC_CUDA_MAX_PLANES];
};

/* Compute plane dimensions, destination Y offsets in the stacked CUDA array,
 * and 64-byte aligned offsets for a single contiguous pinned staging buffer.
 * Returns false on invalid/zero dimensions or overflow. */
bool nvenc_cuda_compute_layout(enum nvenc_cuda_format fmt, uint32_t width, uint32_t height,
			       struct nvenc_cuda_frame_layout *out);

/* ------------------------------------------------------------------------- */
/* Pinned host staging buffer pool                                           */
/* ------------------------------------------------------------------------- */

struct nvenc_cuda_host_ops {
	/* All ops return 0 on success (matching CUDA_SUCCESS), non-zero otherwise. */
	int (*mem_host_alloc)(void **pp, size_t bytesize, unsigned int flags, void *ctx);
	int (*mem_free_host)(void *p, void *ctx);
	int (*mem_host_register)(void *p, size_t bytesize, unsigned int flags, void *ctx);
	int (*mem_host_unregister)(void *p, void *ctx);
	int (*memcpy2d_sync)(const void *src_host, size_t src_pitch, void *dst_array, size_t dst_y, size_t width_bytes,
			     size_t height, void *ctx);
	int (*memcpy2d_async)(const void *src_host, size_t src_pitch, void *dst_array, size_t dst_y, size_t width_bytes,
			      size_t height, void *stream, void *ctx);
	int (*stream_synchronize)(void *stream, void *ctx);
	void *ctx;
};

struct nvenc_cuda_staging_pool {
	uint8_t *buf;
	size_t capacity;
	unsigned int alloc_flags;
	bool wc_unsupported;
};

void nvenc_cuda_staging_init(struct nvenc_cuda_staging_pool *pool);

/* Ensure pool->buf holds at least `required_bytes` of pinned host memory.
 * Reuses existing allocation when capacity >= required_bytes.
 * Reallocates (freeing old buffer first) when required_bytes grows.
 * Tries WRITECOMBINED first (unless previously unsupported), then flags = 0.
 * Returns NULL if cuMemHostAlloc is unavailable or fails. */
uint8_t *nvenc_cuda_staging_acquire(struct nvenc_cuda_staging_pool *pool, size_t required_bytes,
				    const struct nvenc_cuda_host_ops *ops);

/* Release the pinned staging buffer via ops->mem_free_host (safe if empty). */
void nvenc_cuda_staging_free(struct nvenc_cuda_staging_pool *pool, const struct nvenc_cuda_host_ops *ops);

/* Upload host planes to `dst_array`.
 * - Preferred path: pack planes into the persistent pinned staging buffer
 *   (reused across frames -> 1 cuMemHostAlloc, 0 cuMemHostRegister/Unregister),
 *   then issue cuMemcpy2DAsync on `stream` + cuStreamSynchronize (or sync
 *   cuMemcpy2D if no async stream is available).
 * - Fallback path (if pinned allocation unavailable/fails): legacy
 *   cuMemHostRegister -> cuMemcpy2D -> cuMemHostUnregister (always unregistering
 *   registered planes on error).
 * Returns 0 on success or the first failing non-zero error code. */
int nvenc_cuda_upload_frame(struct nvenc_cuda_staging_pool *pool, enum nvenc_cuda_format fmt, uint32_t width,
			    uint32_t height, uint8_t *const plane_data[NVENC_CUDA_MAX_PLANES],
			    const uint32_t plane_linesize[NVENC_CUDA_MAX_PLANES], void *dst_array, void *stream,
			    const struct nvenc_cuda_host_ops *ops, bool *used_pinned_out, bool *used_async_out);

/* ------------------------------------------------------------------------- */
/* OpenGL -> CUDA async stream copy helper                                   */
/* ------------------------------------------------------------------------- */

struct nvenc_cuda_gl_ops {
	void (*enter_graphics)(void *ctx);
	void (*leave_graphics)(void *ctx);
	int (*get_resources)(void *res_out[2], void *ctx);
	int (*graphics_map)(unsigned int count, void *const *resources, void *stream, void *ctx);
	int (*graphics_get_mapped_array)(void **array_out, void *resource, void *ctx);
	int (*memcpy2d_array_sync)(void *src_array, void *dst_array, size_t dst_y, size_t width_bytes, size_t height,
				   void *ctx);
	int (*memcpy2d_array_async)(void *src_array, void *dst_array, size_t dst_y, size_t width_bytes, size_t height,
				    void *stream, void *ctx);
	int (*graphics_unmap)(unsigned int count, void *const *resources, void *stream, void *ctx);
	int (*stream_synchronize)(void *stream, void *ctx);
	void *ctx;
};

/* Execute OpenGL -> CUDA array copy with minimal graphics-lock hold time:
 * - Async path (stream != NULL && memcpy2d_array_async != NULL &&
 *   stream_synchronize != NULL):
 *     enter_graphics -> get_resources -> graphics_map(stream) ->
 *     memcpy2d_array_async(Y, stream) -> memcpy2d_array_async(UV, stream) ->
 *     graphics_unmap(stream) -> leave_graphics -> stream_synchronize(stream)
 * - Fallback sync path:
 *     enter_graphics -> get_resources -> graphics_map(NULL) ->
 *     memcpy2d_array_sync(Y) -> memcpy2d_array_sync(UV) ->
 *     graphics_unmap(NULL) -> leave_graphics
 * Returns 0 on success or the failing non-zero error code. */
int nvenc_cuda_gl_copy_surface(uint32_t width, uint32_t height, bool p010, void *dst_array, void *stream,
			       const struct nvenc_cuda_gl_ops *ops, bool *used_async_out);

#ifdef __cplusplus
}
#endif
