/******************************************************************************
    Copyright (C) 2026 obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.
******************************************************************************/

#pragma once

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct OffloadRing obs_gpu_offload_ring_t;

enum obs_gpu_offload_transport {
	OBS_GPU_OFFLOAD_TRANSPORT_DISABLED = 0,
	OBS_GPU_OFFLOAD_TRANSPORT_D3D12_CROSS_ADAPTER = 1,
	OBS_GPU_OFFLOAD_TRANSPORT_D3D11_ASYNC_STAGING = 2,
	OBS_GPU_OFFLOAD_TRANSPORT_DMABUF_PRIME_P2P = 3,
	OBS_GPU_OFFLOAD_TRANSPORT_DMABUF_PRIME_SYSMEM = 4,
	OBS_GPU_OFFLOAD_TRANSPORT_VULKAN_HOST_STAGING = 5,
};

enum obs_gpu_offload_pixel_format {
	OBS_GPU_OFFLOAD_FORMAT_RGBA8 = 0,
	OBS_GPU_OFFLOAD_FORMAT_RGBA16F = 1,
	OBS_GPU_OFFLOAD_FORMAT_NV12 = 2,
	OBS_GPU_OFFLOAD_FORMAT_P010 = 3,
};

enum obs_gpu_offload_policy_mode {
	OBS_GPU_OFFLOAD_POLICY_AUTO = 0,
	OBS_GPU_OFFLOAD_POLICY_FORCE_COPY_ENGINE_RAW = 1,
	OBS_GPU_OFFLOAD_POLICY_FORCE_PRE_CONVERT_YUV = 2,
};

struct obs_gpu_offload_frame_meta {
	uint64_t pts_ns;
	uint32_t width;
	uint32_t height;
	uint32_t pixel_format;
	uint32_t color_space;
	uint32_t color_transfer;
	uint32_t color_range;
	uint16_t max_cll_nits;
	uint16_t max_fall_nits;
	uint64_t frame_bytes;
	uint64_t submitted_at_ns;
	uint64_t fence_value;
	uint64_t shared_handle_id;
};

struct obs_gpu_offload_write_result {
	bool ok;
	uint32_t slot;
	bool evicted_oldest;
	uint64_t evicted_handle_id;
};

struct obs_gpu_offload_read_result {
	bool ok;
	uint32_t slot;
	struct obs_gpu_offload_frame_meta meta;
};

struct obs_gpu_offload_stats {
	uint32_t capacity;
	uint32_t queue_depth;
	uint64_t submitted_frames;
	uint64_t completed_frames;
	uint64_t dropped_offloads;
	uint64_t out_of_order_rejected;
	uint64_t ema_copy_latency_ns;
	double throughput_mb_s;
	uint32_t transport;
};

struct obs_gpu_offload_format_decision {
	uint32_t transfer_format;
	bool pre_convert_on_gpu_a;
	double estimated_mb_s;
	double link_utilization_percent;
};

obs_gpu_offload_ring_t *obs_gpu_offload_ring_create(uint32_t capacity, uint32_t transport);
void obs_gpu_offload_ring_destroy(obs_gpu_offload_ring_t *ring);

bool obs_gpu_offload_ring_acquire_write(obs_gpu_offload_ring_t *ring, struct obs_gpu_offload_write_result *out);
bool obs_gpu_offload_ring_commit_write(obs_gpu_offload_ring_t *ring, uint32_t slot,
				       const struct obs_gpu_offload_frame_meta *meta);
void obs_gpu_offload_ring_cancel_write(obs_gpu_offload_ring_t *ring, uint32_t slot);
uint32_t obs_gpu_offload_ring_reset(obs_gpu_offload_ring_t *ring, uint64_t *out_handles, uint32_t max_handles);

bool obs_gpu_offload_ring_acquire_read(obs_gpu_offload_ring_t *ring, uint64_t completed_fence,
				       struct obs_gpu_offload_read_result *out);
bool obs_gpu_offload_ring_release_read(obs_gpu_offload_ring_t *ring, uint32_t slot, uint64_t completed_at_ns);
bool obs_gpu_offload_ring_stats(const obs_gpu_offload_ring_t *ring, struct obs_gpu_offload_stats *out);

bool obs_gpu_offload_select_format(uint32_t width, uint32_t height, double fps, bool hdr, uint8_t gpu_a_sm_percent,
				   uint8_t pcie_gen, uint8_t pcie_lanes, bool chipset_dmi, uint32_t policy_mode,
				   struct obs_gpu_offload_format_decision *out);

bool obs_gpu_offload_is_active(void);
void obs_gpu_offload_publish_snapshot(const char *source_adapter_id, const char *dest_adapter_id, const char *transport,
				      const char *pixel_format, uint64_t copy_latency_ns, double throughput_mb_s,
				      uint32_t queue_depth, uint32_t ring_capacity, uint64_t dropped_offloads,
				      uint64_t submitted_frames, uint64_t completed_frames);
void obs_gpu_offload_clear_snapshot(void);
char *obs_gpu_offload_snapshot_json(void);
void obs_gpu_offload_free_string(char *ptr);

#ifdef __cplusplus
}
#endif
