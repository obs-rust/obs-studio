#include "plugins/obs-nvenc/build/obs-nvenc.pch.h"

/*
 * NVENC implementation using CUDA context and OpenGL textures
 */

void cuda_opengl_free(struct nvenc_data *enc)
{
	if (!enc->cu_ctx)
		return;

	cu->cuCtxPushCurrent(enc->cu_ctx);
	for (size_t i = 0; i < enc->input_textures.num; i++) {
		CUgraphicsResource res_y = enc->input_textures.array[i].res_y;
		CUgraphicsResource res_uv = enc->input_textures.array[i].res_uv;
		cu->cuGraphicsUnregisterResource(res_y);
		cu->cuGraphicsUnregisterResource(res_uv);
	}
	cu->cuCtxPopCurrent(NULL);
}

/* ------------------------------------------------------------------------- */
/* Actual encoding stuff                                                     */

static inline bool get_res_for_tex_ids(struct nvenc_data *enc, GLuint tex_id_y, GLuint tex_id_uv,
				       CUgraphicsResource *tex_y, CUgraphicsResource *tex_uv)
{
	bool success = true;

	for (size_t idx = 0; idx < enc->input_textures.num; idx++) {
		struct handle_tex *ht = &enc->input_textures.array[idx];
		if (ht->tex_id != tex_id_y)
			continue;

		*tex_y = ht->res_y;
		*tex_uv = ht->res_uv;
		return success;
	}

	CU_CHECK(cu->cuGraphicsGLRegisterImage(tex_y, tex_id_y, GL_TEXTURE_2D, CU_GRAPHICS_REGISTER_FLAGS_READ_ONLY))
	CU_CHECK(cu->cuGraphicsGLRegisterImage(tex_uv, tex_id_uv, GL_TEXTURE_2D, CU_GRAPHICS_REGISTER_FLAGS_READ_ONLY))

	struct handle_tex ht = {tex_id_y, *tex_y, *tex_uv};
	da_push_back(enc->input_textures, &ht);

unmap:
	if (!success) {
		cu->cuGraphicsUnregisterResource(*tex_y);
		cu->cuGraphicsUnregisterResource(*tex_uv);
	}

	return success;
}

struct cuda_gl_copy_ctx {
	struct nvenc_data *enc;
	struct encoder_texture *tex;
};

static void cuda_gl_enter_graphics(void *ctx)
{
	(void)ctx;
	obs_enter_graphics();
}

static void cuda_gl_leave_graphics(void *ctx)
{
	(void)ctx;
	obs_leave_graphics();
}

static int cuda_gl_get_resources(void *res_out[2], void *ctx)
{
	struct cuda_gl_copy_ctx *gctx = ctx;
	GLuint tex_id_y = *(GLuint *)gs_texture_get_obj(gctx->tex->tex[0]);
	GLuint tex_id_uv = *(GLuint *)gs_texture_get_obj(gctx->tex->tex[1]);
	CUgraphicsResource res_y = NULL;
	CUgraphicsResource res_uv = NULL;

	if (!get_res_for_tex_ids(gctx->enc, tex_id_y, tex_id_uv, &res_y, &res_uv))
		return -1;

	res_out[0] = res_y;
	res_out[1] = res_uv;
	return 0;
}

static int cuda_gl_graphics_map(unsigned int count, void *const *resources, void *stream, void *ctx)
{
	struct cuda_gl_copy_ctx *gctx = ctx;
	CUgraphicsResource mapped[2] = {(CUgraphicsResource)resources[0], (CUgraphicsResource)resources[1]};
	CUresult res = cu->cuGraphicsMapResources(count, mapped, (CUstream)stream);
	cuda_error_check(gctx->enc, res, __func__, "cu->cuGraphicsMapResources");
	return (int)res;
}

static int cuda_gl_get_mapped_array(void **array_out, void *resource, void *ctx)
{
	struct cuda_gl_copy_ctx *gctx = ctx;
	CUarray arr = NULL;
	CUresult res = cu->cuGraphicsSubResourceGetMappedArray(&arr, (CUgraphicsResource)resource, 0, 0);
	cuda_error_check(gctx->enc, res, __func__, "cu->cuGraphicsSubResourceGetMappedArray");
	*array_out = arr;
	return (int)res;
}

static int cuda_gl_memcpy2d_sync(void *src_array, void *dst_array, size_t dst_y, size_t width_bytes, size_t height,
				 void *ctx)
{
	struct cuda_gl_copy_ctx *gctx = ctx;
	CUDA_MEMCPY2D m = {0};
	m.dstMemoryType = CU_MEMORYTYPE_ARRAY;
	m.srcMemoryType = CU_MEMORYTYPE_ARRAY;
	m.srcArray = (CUarray)src_array;
	m.dstArray = (CUarray)dst_array;
	m.dstY = dst_y;
	m.WidthInBytes = width_bytes;
	m.Height = height;

	CUresult res = cu->cuMemcpy2D(&m);
	cuda_error_check(gctx->enc, res, __func__, "cu->cuMemcpy2D(&m)");
	return (int)res;
}

static int cuda_gl_memcpy2d_async(void *src_array, void *dst_array, size_t dst_y, size_t width_bytes, size_t height,
				  void *stream, void *ctx)
{
	struct cuda_gl_copy_ctx *gctx = ctx;
	CUDA_MEMCPY2D m = {0};
	m.dstMemoryType = CU_MEMORYTYPE_ARRAY;
	m.srcMemoryType = CU_MEMORYTYPE_ARRAY;
	m.srcArray = (CUarray)src_array;
	m.dstArray = (CUarray)dst_array;
	m.dstY = dst_y;
	m.WidthInBytes = width_bytes;
	m.Height = height;

	CUresult res = cu->cuMemcpy2DAsync(&m, (CUstream)stream);
	cuda_error_check(gctx->enc, res, __func__, "cu->cuMemcpy2DAsync(&m, stream)");
	return (int)res;
}

static int cuda_gl_graphics_unmap(unsigned int count, void *const *resources, void *stream, void *ctx)
{
	(void)ctx;
	CUgraphicsResource mapped[2] = {(CUgraphicsResource)resources[0], (CUgraphicsResource)resources[1]};
	return (int)cu->cuGraphicsUnmapResources(count, mapped, (CUstream)stream);
}

static int cuda_gl_stream_sync(void *stream, void *ctx)
{
	struct cuda_gl_copy_ctx *gctx = ctx;
	CUresult res = cu->cuStreamSynchronize((CUstream)stream);
	cuda_error_check(gctx->enc, res, __func__, "cu->cuStreamSynchronize(stream)");
	return (int)res;
}

bool cuda_opengl_encode(void *data, struct encoder_texture *tex, int64_t pts, uint64_t lock_key, uint64_t *next_key,
			struct encoder_packet *packet, bool *received_packet)
{
	struct nvenc_data *enc = data;
	struct nv_cuda_surface *surf;
	struct nv_bitstream *bs;
	const bool p010 = obs_encoder_video_tex_active(enc->encoder, VIDEO_FORMAT_P010);

	if (tex == NULL || tex->tex[0] == NULL) {
		error("Encode failed: bad texture handle");
		*next_key = lock_key;
		return false;
	}

	bs = &enc->bitstreams.array[enc->next_bitstream];
	surf = &enc->surfaces.array[enc->next_bitstream];

	deque_push_back(&enc->dts_list, &pts, sizeof(pts));

	/* ------------------------------------ */
	/* copy to CUDA data                    */

	uint64_t offload_fence = 0ULL;
	bool offload_ring_ok = false;
	if (enc->offload.active) {
		const uint64_t now_ns = os_gettime_ns();
		video_t *video = obs_encoder_video(enc->encoder);
		if (video) {
			obs_gpu_offload_encoder_sync_skipped_frames(&enc->offload,
								    video_output_get_skipped_frames(video),
								    &enc->offload_last_skipped, now_ns);
		}
		offload_ring_ok = obs_gpu_offload_encoder_begin_transfer(
			&enc->offload, pts, (uint64_t)(uintptr_t)tex->tex[0], now_ns, NULL, &offload_fence);
	}

	struct cuda_gl_copy_ctx gctx = {.enc = enc, .tex = tex};
	struct nvenc_cuda_gl_ops ops = {
		.enter_graphics = cuda_gl_enter_graphics,
		.leave_graphics = cuda_gl_leave_graphics,
		.get_resources = cuda_gl_get_resources,
		.graphics_map = cuda_gl_graphics_map,
		.graphics_get_mapped_array = cuda_gl_get_mapped_array,
		.memcpy2d_array_sync = cuda_gl_memcpy2d_sync,
		.memcpy2d_array_async = cu->cuMemcpy2DAsync ? cuda_gl_memcpy2d_async : NULL,
		.graphics_unmap = cuda_gl_graphics_unmap,
		.stream_synchronize = cu->cuStreamSynchronize ? cuda_gl_stream_sync : NULL,
		.ctx = &gctx,
	};

	if (!cuda_error_check(enc, cu->cuCtxPushCurrent(enc->cu_ctx), __func__, "cu->cuCtxPushCurrent(enc->cu_ctx)")) {
		if (enc->offload.active) {
			obs_gpu_offload_encoder_drop_frame(&enc->offload, os_gettime_ns());
		}
		return false;
	}

	int rc = nvenc_cuda_gl_copy_surface(enc->cx, enc->cy, p010, surf->tex, enc->cu_stream, &ops, NULL);

	if (!cuda_error_check(enc, cu->cuCtxPopCurrent(NULL), __func__, "cu->cuCtxPopCurrent(NULL)")) {
		if (enc->offload.active) {
			obs_gpu_offload_encoder_drop_frame(&enc->offload, os_gettime_ns());
		}
		return false;
	}

	if (rc != 0) {
		if (enc->offload.active) {
			obs_gpu_offload_encoder_drop_frame(&enc->offload, os_gettime_ns());
		}
		return false;
	}

	/* ------------------------------------ */
	/* map output tex so nvenc can use it   */

	NV_ENC_MAP_INPUT_RESOURCE map = {NV_ENC_MAP_INPUT_RESOURCE_VER};
	map.registeredResource = surf->res;
	map.mappedBufferFmt = p010 ? NV_ENC_BUFFER_FORMAT_YUV420_10BIT : NV_ENC_BUFFER_FORMAT_NV12;

	if (NV_FAILED(nv.nvEncMapInputResource(enc->session, &map))) {
		if (enc->offload.active) {
			obs_gpu_offload_encoder_drop_frame(&enc->offload, os_gettime_ns());
		}
		return false;
	}

	surf->mapped_res = map.mappedResource;

	/* ------------------------------------ */
	/* do actual encode call                */

	const bool ok = nvenc_encode_base(enc, bs, surf->mapped_res, pts, packet, received_packet);
	if (ok) {
		if (offload_ring_ok) {
			obs_gpu_offload_encoder_complete_transfer(&enc->offload, offload_fence, os_gettime_ns());
		}
	} else if (enc->offload.active) {
		obs_gpu_offload_encoder_drop_frame(&enc->offload, os_gettime_ns());
	}
	return ok;
}
