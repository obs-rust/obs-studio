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
typedef struct OffloadSession obs_gpu_offload_session_t;

#define OBS_GPU_OFFLOAD_API_VERSION 1u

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
	OBS_GPU_OFFLOAD_FORMAT_BGRA8 = 1,
	OBS_GPU_OFFLOAD_FORMAT_RGBA16F = 2,
	OBS_GPU_OFFLOAD_FORMAT_R10G10B10A2 = 3,
	OBS_GPU_OFFLOAD_FORMAT_NV12 = 4,
	OBS_GPU_OFFLOAD_FORMAT_P010 = 5,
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

struct obs_gpu_offload_session_config {
	const char *source_adapter_id;
	const char *dest_adapter_id;
	uint32_t transport;
	uint32_t pixel_format;
	uint32_t ring_capacity;
	uint64_t publish_interval_ns;
};

struct obs_gpu_offload_session_summary {
	uint64_t submitted_frames;
	uint64_t completed_frames;
	uint64_t dropped_offloads;
	uint64_t ema_copy_latency_ns;
	uint64_t p50_copy_latency_ns;
	uint64_t p95_copy_latency_ns;
	double mean_throughput_mb_s;
	uint32_t ring_capacity;
	uint32_t transport;
	uint32_t pixel_format;
};

/* Static function-pointer vtable returned by `gpu_offload_get_api` on
 * `obs_get_proc_handler()`. Allows encoder plugins to drive offload rings and
 * ref-counted sessions without expanding libobs's public DLL/SO symbol set. */
struct obs_gpu_offload_api {
	uint32_t abi_version;
	obs_gpu_offload_ring_t *(*ring_create)(uint32_t capacity, uint32_t transport);
	void (*ring_destroy)(obs_gpu_offload_ring_t *ring);
	bool (*ring_acquire_write)(obs_gpu_offload_ring_t *ring, struct obs_gpu_offload_write_result *out);
	bool (*ring_commit_write)(obs_gpu_offload_ring_t *ring, uint32_t slot,
				  const struct obs_gpu_offload_frame_meta *meta);
	void (*ring_cancel_write)(obs_gpu_offload_ring_t *ring, uint32_t slot);
	uint32_t (*ring_reset)(obs_gpu_offload_ring_t *ring, uint64_t *out_handles, uint32_t max_handles);
	bool (*ring_acquire_read)(obs_gpu_offload_ring_t *ring, uint64_t completed_fence,
				  struct obs_gpu_offload_read_result *out);
	bool (*ring_release_read)(obs_gpu_offload_ring_t *ring, uint32_t slot, uint64_t completed_at_ns);
	bool (*ring_stats)(const obs_gpu_offload_ring_t *ring, struct obs_gpu_offload_stats *out);
	bool (*select_format)(uint32_t width, uint32_t height, double fps, bool hdr, uint8_t gpu_a_sm_percent,
			      uint8_t pcie_gen, uint8_t pcie_lanes, bool chipset_dmi, uint32_t policy_mode,
			      struct obs_gpu_offload_format_decision *out);
	bool (*is_active)(void);
	void (*publish_snapshot)(const char *source_adapter_id, const char *dest_adapter_id, const char *transport,
				 const char *pixel_format, uint64_t copy_latency_ns, double throughput_mb_s,
				 uint32_t queue_depth, uint32_t ring_capacity, uint64_t dropped_offloads,
				 uint64_t submitted_frames, uint64_t completed_frames);
	void (*clear_snapshot)(void);
	char *(*snapshot_json)(void);
	void (*free_string)(char *ptr);
	obs_gpu_offload_session_t *(*session_create)(const struct obs_gpu_offload_session_config *config);
	void (*session_destroy)(obs_gpu_offload_session_t *session);
	obs_gpu_offload_ring_t *(*session_ring)(obs_gpu_offload_session_t *session);
	bool (*session_acquire_write)(obs_gpu_offload_session_t *session, struct obs_gpu_offload_write_result *out);
	bool (*session_commit_write)(obs_gpu_offload_session_t *session, uint32_t slot,
				     const struct obs_gpu_offload_frame_meta *meta);
	void (*session_cancel_write)(obs_gpu_offload_session_t *session, uint32_t slot);
	bool (*session_acquire_read)(obs_gpu_offload_session_t *session, uint64_t completed_fence,
				     struct obs_gpu_offload_read_result *out);
	bool (*session_release_read)(obs_gpu_offload_session_t *session, uint32_t slot, uint64_t completed_at_ns);
	bool (*session_record_transfer)(obs_gpu_offload_session_t *session, uint64_t pts_ns, uint32_t width,
					uint32_t height, uint64_t frame_bytes, uint64_t submitted_at_ns,
					uint64_t completed_at_ns);
	void (*session_record_drop)(obs_gpu_offload_session_t *session, uint64_t now_ns);
	bool (*session_maybe_publish)(obs_gpu_offload_session_t *session, uint64_t now_ns);
	bool (*session_summary)(const obs_gpu_offload_session_t *session, struct obs_gpu_offload_session_summary *out);
	uint32_t (*active_session_count)(void);
	void (*set_live_profiler_active)(bool active);
	bool (*is_live_profiler_active)(void);
	const char *(*transport_name)(uint32_t transport);
	const char *(*pixel_format_name)(uint32_t pixel_format);
	uint32_t (*parse_policy_mode)(const char *policy_name);
};

/* Internal libobs declarations (hidden from libobs's public ABI). */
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

obs_gpu_offload_session_t *obs_gpu_offload_session_create(const struct obs_gpu_offload_session_config *config);
void obs_gpu_offload_session_destroy(obs_gpu_offload_session_t *session);
obs_gpu_offload_ring_t *obs_gpu_offload_session_ring(obs_gpu_offload_session_t *session);
bool obs_gpu_offload_session_acquire_write(obs_gpu_offload_session_t *session,
					   struct obs_gpu_offload_write_result *out);
bool obs_gpu_offload_session_commit_write(obs_gpu_offload_session_t *session, uint32_t slot,
					  const struct obs_gpu_offload_frame_meta *meta);
void obs_gpu_offload_session_cancel_write(obs_gpu_offload_session_t *session, uint32_t slot);
bool obs_gpu_offload_session_acquire_read(obs_gpu_offload_session_t *session, uint64_t completed_fence,
					  struct obs_gpu_offload_read_result *out);
bool obs_gpu_offload_session_release_read(obs_gpu_offload_session_t *session, uint32_t slot, uint64_t completed_at_ns);
bool obs_gpu_offload_session_record_transfer(obs_gpu_offload_session_t *session, uint64_t pts_ns, uint32_t width,
					     uint32_t height, uint64_t frame_bytes, uint64_t submitted_at_ns,
					     uint64_t completed_at_ns);
void obs_gpu_offload_session_record_drop(obs_gpu_offload_session_t *session, uint64_t now_ns);
bool obs_gpu_offload_session_maybe_publish(obs_gpu_offload_session_t *session, uint64_t now_ns);
bool obs_gpu_offload_session_summary(const obs_gpu_offload_session_t *session,
				     struct obs_gpu_offload_session_summary *out);
uint32_t obs_gpu_offload_active_session_count(void);
void obs_gpu_offload_set_live_profiler_active(bool active);
bool obs_gpu_offload_is_live_profiler_active(void);
const char *obs_gpu_offload_transport_name(uint32_t transport);
const char *obs_gpu_offload_pixel_format_name(uint32_t pixel_format);
uint32_t obs_gpu_offload_parse_policy_mode(const char *policy_name);
const struct obs_gpu_offload_api *obs_gpu_offload_api_table(void);

#ifdef __cplusplus
}
#endif
