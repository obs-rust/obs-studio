/* Cross-GPU DMA-BUF PRIME DRM_FORMAT_MOD_LINEAR negotiation and Linux
 * cross-adapter offload routing (obs-rust/obs-studio#6979, #6894).
 * Platform neutral, so cmocka tests it directly
 * (test/cmocka/test_gl_cross_adapter.c). */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define OBS_DRM_FORMAT_MOD_LINEAR 0ULL
#define OBS_DRM_FORMAT_MOD_INVALID 0x00ffffffffffffffULL
#define OBS_GL_DEFAULT_OFFLOAD_RING_CAPACITY 3U

enum obs_gl_cross_adapter_transport {
	OBS_GL_TRANSPORT_DISABLED = 0,
	OBS_GL_TRANSPORT_DIRECT_SAME_NODE = 1,
	OBS_GL_TRANSPORT_DMABUF_PRIME_P2P = 2,
	OBS_GL_TRANSPORT_DMABUF_PRIME_SYSMEM = 3,
	OBS_GL_TRANSPORT_HOST_STAGING_RING = 4,
};

struct obs_gl_cross_adapter_caps {
	bool same_render_node;
	bool prime_export_supported;
	bool prime_import_supported;
	bool p2p_bar_available;
	bool dma_fence_sync_available;
	bool host_staging_available;
	uint64_t negotiated_modifier;
};

struct obs_gl_cross_adapter_plan {
	enum obs_gl_cross_adapter_transport transport;
	uint32_t ring_capacity;
	uint64_t modifier;
	bool uses_linear_dmabuf;
};

enum obs_gl_linux_encoder_route {
	OBS_GL_ROUTE_DIRECT_DMABUF = 0,
	OBS_GL_ROUTE_ASYNC_OFFLOAD_RING = 1,
	OBS_GL_ROUTE_LEGACY_CPU_FALLBACK = 2,
};

struct obs_gl_linux_encoder_route_inputs {
	bool same_render_node;
	bool offload_enabled;
	enum obs_gl_cross_adapter_transport transport;
	bool gpu_tex_active;
	bool cpu_scaling_active;
	bool target_node_usable;
};

static inline bool obs_gl_modifier_list_contains(const uint64_t *mods, size_t count, uint64_t target)
{
	if (!mods)
		return false;
	for (size_t i = 0; i < count; i++) {
		if (mods[i] == target)
			return true;
	}
	return false;
}

/* Negotiates a DRM format modifier between producer and consumer render nodes.
 * Cross-GPU transfers MUST select DRM_FORMAT_MOD_LINEAR (0) and never share
 * vendor-tiled modifiers across distinct GPUs. Same-GPU transfers prefer
 * shared tiled modifiers first for optimal VRAM locality. */
static inline uint64_t obs_gl_negotiate_dmabuf_modifier(const uint64_t *src_mods, size_t src_count,
							const uint64_t *dst_mods, size_t dst_count,
							bool same_render_node)
{
	if (!src_mods || !dst_mods || src_count == 0 || dst_count == 0)
		return OBS_DRM_FORMAT_MOD_INVALID;

	if (!same_render_node) {
		if (obs_gl_modifier_list_contains(src_mods, src_count, OBS_DRM_FORMAT_MOD_LINEAR) &&
		    obs_gl_modifier_list_contains(dst_mods, dst_count, OBS_DRM_FORMAT_MOD_LINEAR)) {
			return OBS_DRM_FORMAT_MOD_LINEAR;
		}
		return OBS_DRM_FORMAT_MOD_INVALID;
	}

	/* Same render node: prefer shared non-linear tiled modifier first. */
	for (size_t i = 0; i < src_count; i++) {
		const uint64_t m = src_mods[i];
		if (m == OBS_DRM_FORMAT_MOD_LINEAR || m == OBS_DRM_FORMAT_MOD_INVALID)
			continue;
		if (obs_gl_modifier_list_contains(dst_mods, dst_count, m))
			return m;
	}

	if (obs_gl_modifier_list_contains(src_mods, src_count, OBS_DRM_FORMAT_MOD_LINEAR) &&
	    obs_gl_modifier_list_contains(dst_mods, dst_count, OBS_DRM_FORMAT_MOD_LINEAR)) {
		return OBS_DRM_FORMAT_MOD_LINEAR;
	}

	return OBS_DRM_FORMAT_MOD_INVALID;
}

static inline struct obs_gl_cross_adapter_plan
obs_gl_select_cross_adapter_plan(const struct obs_gl_cross_adapter_caps *caps)
{
	struct obs_gl_cross_adapter_plan disabled = {OBS_GL_TRANSPORT_DISABLED, 0U, OBS_DRM_FORMAT_MOD_INVALID, false};
	if (!caps)
		return disabled;

	if (caps->same_render_node) {
		struct obs_gl_cross_adapter_plan direct = {OBS_GL_TRANSPORT_DIRECT_SAME_NODE, 0U,
							   caps->negotiated_modifier, false};
		return direct;
	}

	if (caps->prime_export_supported && caps->prime_import_supported && caps->dma_fence_sync_available &&
	    caps->negotiated_modifier == OBS_DRM_FORMAT_MOD_LINEAR) {
		struct obs_gl_cross_adapter_plan prime = {
			caps->p2p_bar_available ? OBS_GL_TRANSPORT_DMABUF_PRIME_P2P
						: OBS_GL_TRANSPORT_DMABUF_PRIME_SYSMEM,
			OBS_GL_DEFAULT_OFFLOAD_RING_CAPACITY,
			OBS_DRM_FORMAT_MOD_LINEAR,
			true,
		};
		return prime;
	}

	if (caps->host_staging_available) {
		struct obs_gl_cross_adapter_plan host = {OBS_GL_TRANSPORT_HOST_STAGING_RING,
							 OBS_GL_DEFAULT_OFFLOAD_RING_CAPACITY,
							 OBS_DRM_FORMAT_MOD_INVALID, false};
		return host;
	}

	return disabled;
}

static inline enum obs_gl_linux_encoder_route
obs_gl_decide_linux_encoder_route(const struct obs_gl_linux_encoder_route_inputs *in)
{
	if (!in || !in->gpu_tex_active || in->cpu_scaling_active || !in->target_node_usable)
		return OBS_GL_ROUTE_LEGACY_CPU_FALLBACK;

	if (in->same_render_node)
		return OBS_GL_ROUTE_DIRECT_DMABUF;

	if (in->offload_enabled && in->transport != OBS_GL_TRANSPORT_DISABLED)
		return OBS_GL_ROUTE_ASYNC_OFFLOAD_RING;

	return OBS_GL_ROUTE_LEGACY_CPU_FALLBACK;
}

#ifdef __cplusplus
}
#endif
