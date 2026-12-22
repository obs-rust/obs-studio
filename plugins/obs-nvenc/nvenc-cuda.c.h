#include "plugins/obs-nvenc/build/obs-nvenc.pch.h"

/*
 * NVENC implementation using CUDA context and arrays
 */

/* ------------------------------------------------------------------------- */
/* CUDA Context management                                                   */

#ifndef _WIN32
struct nvenc_cuda_adapter_query {
	char *buf;
	size_t buf_len;
};

static bool nvenc_cuda_first_adapter_cb(void *param, const char *name, uint32_t id)
{
	struct nvenc_cuda_adapter_query *q = param;
	if (id != 0 || !name || !*name) {
		return true;
	}
	(void)snprintf(q->buf, q->buf_len, "%s", name);
	return false;
}

static bool nvenc_cuda_lookup_by_ordinal(int ordinal, int *out_device, void *param)
{
	(void)param;
	CUdevice dev = 0;
	if (cu->cuDeviceGet(&dev, ordinal) != CUDA_SUCCESS) {
		return false;
	}
	*out_device = (int)dev;
	return true;
}

static bool nvenc_cuda_lookup_by_pci(const char *pci_bus_id, int *out_device, void *param)
{
	(void)param;
	if (!cu->cuDeviceGetByPCIBusId) {
		return false;
	}
	CUdevice dev = 0;
	if (cu->cuDeviceGetByPCIBusId(&dev, pci_bus_id) != CUDA_SUCCESS) {
		return false;
	}
	*out_device = (int)dev;
	return true;
}
#endif

bool cuda_ctx_init(struct nvenc_data *enc, obs_data_t *settings, const bool texture)
{
#ifdef _WIN32
	if (texture)
		return true;
#endif

	int count;
	CUdevice device;

	int gpu = (int)obs_data_get_int(settings, "device");
#ifndef _WIN32
	/* CUDA can do fairly efficient cross-GPU OpenGL mappings, allow it as
	 * a hidden option or when cross-GPU offload is explicitly enabled (#6979, #7517). */
	const bool has_offload_gpu = obs_data_has_user_value(settings, "gpu_offload_cuda_device");
	const int offload_gpu = (int)obs_data_get_int(settings, "gpu_offload_cuda_device");
	const char *offload_dev = obs_data_get_string(settings, "gpu_offload_device");
	const bool offload_enabled = obs_data_get_bool(settings, "gpu_offload_enabled") || has_offload_gpu ||
				     (offload_dev && *offload_dev);
	struct nvenc_cuda_offload_target offload_target;
	nvenc_cuda_parse_offload_target(offload_dev, has_offload_gpu, offload_gpu, &offload_target);
	bool force_cuda_tex = obs_data_get_bool(settings, "force_cuda_tex") || offload_enabled;
	if (offload_enabled) {
		enc->offload_cross_adapter = true;
		enc->offload_transport = texture ? OBS_GPU_OFFLOAD_TRANSPORT_DMABUF_PRIME_SYSMEM
						 : OBS_GPU_OFFLOAD_TRANSPORT_VULKAN_HOST_STAGING;
		obs_enter_graphics();
		struct nvenc_cuda_adapter_query query = {enc->offload_source_id, sizeof(enc->offload_source_id)};
		gs_enum_adapters(nvenc_cuda_first_adapter_cb, &query);
		obs_leave_graphics();
		if (offload_dev && *offload_dev) {
			(void)snprintf(enc->offload_dest_id, sizeof(enc->offload_dest_id), "%s", offload_dev);
		} else if (offload_target.kind == NVENC_CUDA_OFFLOAD_TARGET_ORDINAL) {
			(void)snprintf(enc->offload_dest_id, sizeof(enc->offload_dest_id), "cuda:%d",
				       offload_target.ordinal);
		} else {
			(void)snprintf(enc->offload_dest_id, sizeof(enc->offload_dest_id), "cuda:%d",
				       gpu >= 0 ? gpu : 0);
		}
	}
#endif

	if (gpu == -1)
		gpu = 0;

	CU_FAILED(cu->cuInit(0))
	CU_FAILED(cu->cuDeviceGetCount(&count))
	if (!count) {
		NV_FAIL("No CUDA devices found");
		return false;
	}
#ifdef _WIN32
	CU_FAILED(cu->cuDeviceGet(&device, gpu))
#else
	if (!texture || force_cuda_tex) {
		if (offload_enabled && offload_target.kind != NVENC_CUDA_OFFLOAD_TARGET_NONE) {
			int resolved_dev = 0;
			if (!nvenc_cuda_select_offload_device(&offload_target, gpu, count, nvenc_cuda_lookup_by_ordinal,
							      nvenc_cuda_lookup_by_pci, NULL, &resolved_dev)) {
				error("Requested NVENC offload CUDA target '%s' is not usable",
				      (offload_dev && *offload_dev) ? offload_dev : "cuda");
				return false;
			}
			device = (CUdevice)resolved_dev;
			if (offload_target.kind == NVENC_CUDA_OFFLOAD_TARGET_PCI) {
				info("Bound NVENC CUDA encoder to explicit PCI GPU '%s' (CUDA device %d)",
				     offload_target.pci_bus_id, (int)device);
			}
		} else {
			CU_FAILED(cu->cuDeviceGet(&device, gpu))
		}
	} else {
		unsigned int ctx_count = 0;
		CUdevice devices[2];

		obs_enter_graphics();
		CUresult res = cu->cuGLGetDevices(&ctx_count, devices, 2, CU_GL_DEVICE_LIST_ALL);
		obs_leave_graphics();

		if (res != CUDA_SUCCESS || !ctx_count) {
			/* Probably running on iGPU, should just fall back to
			 * non-texture encoder. */
			if (res == CUDA_ERROR_INVALID_GRAPHICS_CONTEXT) {
				info("Not running on NVIDIA GPU, falling back "
				     "to non-texture encoder");
			} else {
				const char *name, *desc;
				if (cuda_get_error_desc(res, &name, &desc)) {
					error("Failed to get a CUDA device for "
					      "the current OpenGL context: "
					      "%s: %s",
					      name, desc);
				} else {
					error("Failed to get a CUDA device for "
					      "the current OpenGL context: %d",
					      res);
				}
			}
			return false;
		}

		/* Documentation indicates this should only ever happen with
		 * SLI, i.e. never for OBS. */
		if (ctx_count > 1) {
			warn("Got more than one CUDA devices for OpenGL context,"
			     " this is untested.");
		}

		device = devices[0];
		debug("Loading up CUDA on device %u", device);
	}
#endif
	CU_FAILED(cu->cuCtxCreate(&enc->cu_ctx, 0, device))
	nvenc_cuda_staging_init(&enc->cu_staging);
	if (cu->cuStreamCreate) {
		CUresult stream_res = cu->cuStreamCreate(&enc->cu_stream, CU_STREAM_NON_BLOCKING);
		if (stream_res != CUDA_SUCCESS) {
			warn("cuStreamCreate(CU_STREAM_NON_BLOCKING) failed (%d), falling back to legacy stream",
			     (int)stream_res);
			enc->cu_stream = NULL;
		}
	}
	CU_FAILED(cu->cuCtxPopCurrent(NULL))

	return true;
}

static int cuda_host_mem_free(void *p, void *ctx)
{
	(void)ctx;
	if (!cu || !cu->cuMemFreeHost)
		return 0;
	return (int)cu->cuMemFreeHost(p);
}

void cuda_ctx_free(struct nvenc_data *enc)
{
	if (enc->cu_ctx) {
		cu->cuCtxPushCurrent(enc->cu_ctx);
		if (enc->cu_stream) {
			if (cu->cuStreamSynchronize)
				cu->cuStreamSynchronize(enc->cu_stream);
			if (cu->cuStreamDestroy)
				cu->cuStreamDestroy(enc->cu_stream);
			enc->cu_stream = NULL;
		}
		struct nvenc_cuda_host_ops free_ops = {
			.mem_free_host = cu->cuMemFreeHost ? cuda_host_mem_free : NULL,
			.ctx = enc,
		};
		nvenc_cuda_staging_free(&enc->cu_staging, &free_ops);
		cu->cuCtxPopCurrent(NULL);

		cu->cuCtxPopCurrent(NULL);
		cu->cuCtxDestroy(enc->cu_ctx);
		enc->cu_ctx = NULL;
	}
}

/* ------------------------------------------------------------------------- */
/* CUDA Surface management                                                   */

static bool cuda_surface_init(struct nvenc_data *enc, struct nv_cuda_surface *nvsurf)
{
	const bool p010 = obs_encoder_video_tex_active(enc->encoder, VIDEO_FORMAT_P010);
	CUDA_ARRAY3D_DESCRIPTOR desc;
	desc.Width = enc->cx;
	desc.Height = enc->cy;
	desc.Depth = 0;
	desc.Flags = CUDA_ARRAY3D_SURFACE_LDST;
	desc.NumChannels = 1;

	if (!enc->non_texture) {
		desc.Format = p010 ? CU_AD_FORMAT_UNSIGNED_INT16 : CU_AD_FORMAT_UNSIGNED_INT8;
		desc.Height = enc->cy + enc->cy / 2;
	} else {
		switch (enc->surface_format) {
		case NV_ENC_BUFFER_FORMAT_NV12:
			desc.Format = CU_AD_FORMAT_UNSIGNED_INT8;
			// Additional half-height plane for UV data
			desc.Height += enc->cy / 2;
			break;
		case NV_ENC_BUFFER_FORMAT_YUV420_10BIT:
			desc.Format = CU_AD_FORMAT_UNSIGNED_INT16; // 2 bytes per element
			desc.Height += enc->cy / 2;
			break;
		case NV_ENC_BUFFER_FORMAT_YUV444:
			desc.Format = CU_AD_FORMAT_UNSIGNED_INT8;
			desc.Height *= 3; // 3 full-size planes
			break;
		default:
			error("Unknown input format: %d", enc->surface_format);
			return false;
		}
	}

	CU_FAILED(cu->cuArray3DCreate(&nvsurf->tex, &desc))

	NV_ENC_REGISTER_RESOURCE res = {0};
	res.version = NV_ENC_REGISTER_RESOURCE_VER;
	res.resourceType = NV_ENC_INPUT_RESOURCE_TYPE_CUDAARRAY;
	res.resourceToRegister = (void *)nvsurf->tex;
	res.width = enc->cx;
	res.height = enc->cy;
	res.pitch = (uint32_t)(desc.Width * desc.NumChannels);
	if (!enc->non_texture) {
		res.bufferFormat = p010 ? NV_ENC_BUFFER_FORMAT_YUV420_10BIT : NV_ENC_BUFFER_FORMAT_NV12;
	} else {
		res.bufferFormat = enc->surface_format;
	}

	if (NV_FAILED(nv.nvEncRegisterResource(enc->session, &res))) {
		return false;
	}

	nvsurf->res = res.registeredResource;
	nvsurf->mapped_res = NULL;
	return true;
}

bool cuda_init_surfaces(struct nvenc_data *enc)
{
	switch (enc->in_format) {
	case VIDEO_FORMAT_P010:
		enc->surface_format = NV_ENC_BUFFER_FORMAT_YUV420_10BIT;
		break;
	case VIDEO_FORMAT_I444:
		enc->surface_format = NV_ENC_BUFFER_FORMAT_YUV444;
		break;
	default:
		enc->surface_format = NV_ENC_BUFFER_FORMAT_NV12;
	}

	da_reserve(enc->surfaces, enc->buf_count);

	CU_FAILED(cu->cuCtxPushCurrent(enc->cu_ctx))
	for (uint32_t i = 0; i < enc->buf_count; i++) {
		struct nv_cuda_surface buf;
		if (!cuda_surface_init(enc, &buf)) {
			return false;
		}

		da_push_back(enc->surfaces, &buf);
	}
	CU_FAILED(cu->cuCtxPopCurrent(NULL))

	return true;
}

static void cuda_surface_free(struct nvenc_data *enc, struct nv_cuda_surface *nvsurf)
{
	if (nvsurf->res) {
		if (nvsurf->mapped_res) {
			nv.nvEncUnmapInputResource(enc->session, nvsurf->mapped_res);
		}
		nv.nvEncUnregisterResource(enc->session, nvsurf->res);
		cu->cuArrayDestroy(nvsurf->tex);
	}
}

void cuda_free_surfaces(struct nvenc_data *enc)
{
	if (!enc->cu_ctx)
		return;

	cu->cuCtxPushCurrent(enc->cu_ctx);
	for (size_t i = 0; i < enc->surfaces.num; i++) {
		cuda_surface_free(enc, &enc->surfaces.array[i]);
	}
	cu->cuCtxPopCurrent(NULL);
}

/* ------------------------------------------------------------------------- */
/* Actual encoding stuff                                                     */

static int cuda_host_mem_alloc(void **pp, size_t bytesize, unsigned int flags, void *ctx)
{
	(void)ctx;
	unsigned int cu_flags = (flags & NVENC_CUDA_HOSTALLOC_WRITECOMBINED) ? CU_MEMHOSTALLOC_WRITECOMBINED : 0u;
	return (int)cu->cuMemHostAlloc(pp, bytesize, cu_flags);
}

static int cuda_host_mem_register(void *p, size_t bytesize, unsigned int flags, void *ctx)
{
	struct nvenc_data *enc = ctx;
	CUresult res = cu->cuMemHostRegister(p, bytesize, flags);
	cuda_error_check(enc, res, __func__, "cu->cuMemHostRegister");
	return (int)res;
}

static int cuda_host_mem_unregister(void *p, void *ctx)
{
	(void)ctx;
	return (int)cu->cuMemHostUnregister(p);
}

static int cuda_host_memcpy2d_sync(const void *src_host, size_t src_pitch, void *dst_array, size_t dst_y,
				   size_t width_bytes, size_t height, void *ctx)
{
	struct nvenc_data *enc = ctx;
	CUDA_MEMCPY2D m = {0};
	m.srcMemoryType = CU_MEMORYTYPE_HOST;
	m.srcHost = src_host;
	m.srcPitch = src_pitch;
	m.dstMemoryType = CU_MEMORYTYPE_ARRAY;
	m.dstArray = (CUarray)dst_array;
	m.dstY = dst_y;
	m.WidthInBytes = width_bytes;
	m.Height = height;

	CUresult res = cu->cuMemcpy2D(&m);
	cuda_error_check(enc, res, __func__, "cu->cuMemcpy2D(&m)");
	return (int)res;
}

static int cuda_host_memcpy2d_async(const void *src_host, size_t src_pitch, void *dst_array, size_t dst_y,
				    size_t width_bytes, size_t height, void *stream, void *ctx)
{
	struct nvenc_data *enc = ctx;
	CUDA_MEMCPY2D m = {0};
	m.srcMemoryType = CU_MEMORYTYPE_HOST;
	m.srcHost = src_host;
	m.srcPitch = src_pitch;
	m.dstMemoryType = CU_MEMORYTYPE_ARRAY;
	m.dstArray = (CUarray)dst_array;
	m.dstY = dst_y;
	m.WidthInBytes = width_bytes;
	m.Height = height;

	CUresult res = cu->cuMemcpy2DAsync(&m, (CUstream)stream);
	cuda_error_check(enc, res, __func__, "cu->cuMemcpy2DAsync(&m, stream)");
	return (int)res;
}

static int cuda_host_stream_sync(void *stream, void *ctx)
{
	struct nvenc_data *enc = ctx;
	CUresult res = cu->cuStreamSynchronize((CUstream)stream);
	cuda_error_check(enc, res, __func__, "cu->cuStreamSynchronize(stream)");
	return (int)res;
}

static inline bool copy_frame(struct nvenc_data *enc, struct encoder_frame *frame, struct nv_cuda_surface *surf)
{
	enum nvenc_cuda_format fmt;
	if (enc->surface_format == NV_ENC_BUFFER_FORMAT_NV12) {
		fmt = NVENC_CUDA_FMT_NV12;
	} else if (enc->surface_format == NV_ENC_BUFFER_FORMAT_YUV420_10BIT) {
		fmt = NVENC_CUDA_FMT_P010;
	} else {
		fmt = NVENC_CUDA_FMT_I444;
	}

	uint8_t *planes[NVENC_CUDA_MAX_PLANES] = {frame->data[0], frame->data[1], frame->data[2]};
	uint32_t linesizes[NVENC_CUDA_MAX_PLANES] = {frame->linesize[0], frame->linesize[1], frame->linesize[2]};

	struct nvenc_cuda_host_ops ops = {
		.mem_host_alloc = (cu->cuMemHostAlloc && cu->cuMemFreeHost) ? cuda_host_mem_alloc : NULL,
		.mem_free_host = cu->cuMemFreeHost ? cuda_host_mem_free : NULL,
		.mem_host_register = cuda_host_mem_register,
		.mem_host_unregister = cuda_host_mem_unregister,
		.memcpy2d_sync = cuda_host_memcpy2d_sync,
		.memcpy2d_async = cu->cuMemcpy2DAsync ? cuda_host_memcpy2d_async : NULL,
		.stream_synchronize = cu->cuStreamSynchronize ? cuda_host_stream_sync : NULL,
		.ctx = enc,
	};

	CU_FAILED(cu->cuCtxPushCurrent(enc->cu_ctx))

	int rc = nvenc_cuda_upload_frame(&enc->cu_staging, fmt, enc->cx, enc->cy, planes, linesizes, surf->tex,
					 enc->cu_stream, &ops, NULL, NULL);

	CU_FAILED(cu->cuCtxPopCurrent(NULL))

	return rc == 0;
}

bool cuda_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received_packet)
{
	struct nvenc_data *enc = data;
	struct nv_cuda_surface *surf;
	struct nv_bitstream *bs;

	bs = &enc->bitstreams.array[enc->next_bitstream];
	surf = &enc->surfaces.array[enc->next_bitstream];

	deque_push_back(&enc->dts_list, &frame->pts, sizeof(frame->pts));

	/* ------------------------------------ */
	/* copy to CUDA surface                 */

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
			&enc->offload, frame->pts, (uint64_t)(uintptr_t)surf->tex, now_ns, NULL, &offload_fence);
	}

	if (!copy_frame(enc, frame, surf)) {
		if (enc->offload.active) {
			obs_gpu_offload_encoder_drop_frame(&enc->offload, os_gettime_ns());
		}
		return false;
	}

	/* ------------------------------------ */
	/* map output tex so nvenc can use it   */

	NV_ENC_MAP_INPUT_RESOURCE map = {NV_ENC_MAP_INPUT_RESOURCE_VER};
	map.registeredResource = surf->res;
	map.mappedBufferFmt = enc->surface_format;

	if (NV_FAILED(nv.nvEncMapInputResource(enc->session, &map))) {
		if (enc->offload.active) {
			obs_gpu_offload_encoder_drop_frame(&enc->offload, os_gettime_ns());
		}
		return false;
	}

	surf->mapped_res = map.mappedResource;

	/* ------------------------------------ */
	/* do actual encode call                */

	const bool ok = nvenc_encode_base(enc, bs, surf->mapped_res, frame->pts, packet, received_packet);
	if (ok) {
		if (offload_ring_ok) {
			obs_gpu_offload_encoder_complete_transfer(&enc->offload, offload_fence, os_gettime_ns());
		}
	} else if (enc->offload.active) {
		obs_gpu_offload_encoder_drop_frame(&enc->offload, os_gettime_ns());
	}
	return ok;
}
