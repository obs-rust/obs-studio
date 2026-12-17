/******************************************************************************
    Copyright (C) 2026 obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.
******************************************************************************/

/* Platform-neutral helper for hardware encoder Split-GPU offload sessions.
 * Acquires the `obs_gpu_offload_api` vtable once at encoder start via
 * `obs_get_proc_handler()` ("gpu_offload_get_api"), then calls direct function
 * pointers per frame with zero idle overhead when `handle->session == NULL`. */

#pragma once

#include <inttypes.h>
#include <stddef.h>
#include <string.h>

#include "obs.h"
#include "obs-gpu-offload.h"
#include "util/base.h"

#ifdef __cplusplus
extern "C" {
#endif

struct obs_gpu_offload_handle {
	const struct obs_gpu_offload_api *api;
	obs_gpu_offload_session_t *session;
	uint32_t policy_mode;
};

static inline const char *obs_gpu_offload_policy_name(uint32_t policy_mode)
{
	switch (policy_mode) {
	case OBS_GPU_OFFLOAD_POLICY_FORCE_COPY_ENGINE_RAW:
		return "copy_engine_raw";
	case OBS_GPU_OFFLOAD_POLICY_FORCE_PRE_CONVERT_YUV:
		return "pre_convert_yuv";
	default:
		return "auto";
	}
}

static inline const struct obs_gpu_offload_api *obs_gpu_offload_get_api(void)
{
	proc_handler_t *ph = obs_get_proc_handler();
	if (!ph) {
		return NULL;
	}
	struct calldata cd;
	calldata_init(&cd);
	const struct obs_gpu_offload_api *api = NULL;
	if (proc_handler_call(ph, "gpu_offload_get_api", &cd)) {
		void *ptr = calldata_ptr(&cd, "api");
		const struct obs_gpu_offload_api *cand = (const struct obs_gpu_offload_api *)ptr;
		if (cand && cand->abi_version == OBS_GPU_OFFLOAD_API_VERSION) {
			api = cand;
		}
	}
	calldata_free(&cd);
	return api;
}

static inline bool obs_gpu_offload_handle_start(struct obs_gpu_offload_handle *h, const char *tag,
						const struct obs_gpu_offload_session_config *cfg,
						const char *policy_str)
{
	if (!h || !cfg) {
		return false;
	}
	memset(h, 0, sizeof(*h));
	const struct obs_gpu_offload_api *api = obs_gpu_offload_get_api();
	if (!api || !api->session_create) {
		return false;
	}
	const uint32_t policy_mode = api->parse_policy_mode ? api->parse_policy_mode(policy_str)
							    : (uint32_t)OBS_GPU_OFFLOAD_POLICY_AUTO;
	obs_gpu_offload_session_t *session = api->session_create(cfg);
	if (!session) {
		return false;
	}
	h->api = api;
	h->session = session;
	h->policy_mode = policy_mode;

	const char *prefix = (tag && *tag) ? tag : "obs-gpu-offload";
	const char *src = (cfg->source_adapter_id && *cfg->source_adapter_id) ? cfg->source_adapter_id : "primary";
	const char *dst = (cfg->dest_adapter_id && *cfg->dest_adapter_id) ? cfg->dest_adapter_id : "secondary";
	blog(LOG_INFO,
	     "[%s] Split-GPU offload started: %s -> %s (transport=%s, format=%s, policy=%s, ring=%u, active_sessions=%u)",
	     prefix, src, dst, api->transport_name(cfg->transport), api->pixel_format_name(cfg->pixel_format),
	     obs_gpu_offload_policy_name(policy_mode), cfg->ring_capacity ? cfg->ring_capacity : 3u,
	     api->active_session_count());
	return true;
}

static inline void obs_gpu_offload_handle_stop(struct obs_gpu_offload_handle *h, const char *tag)
{
	if (!h || !h->session || !h->api) {
		return;
	}
	const char *prefix = (tag && *tag) ? tag : "obs-gpu-offload";
	struct obs_gpu_offload_session_summary sum;
	if (h->api->session_summary && h->api->session_summary(h->session, &sum)) {
		blog(LOG_INFO,
		     "[%s] Split-GPU offload stopped: frames=%" PRIu64 "/%" PRIu64 " dropped=%" PRIu64
		     " latency_ms(ema=%.2f p50=%.2f p95=%.2f) throughput=%.1f MB/s transport=%s",
		     prefix, sum.completed_frames, sum.submitted_frames, sum.dropped_offloads,
		     (double)sum.ema_copy_latency_ns / 1000000.0, (double)sum.p50_copy_latency_ns / 1000000.0,
		     (double)sum.p95_copy_latency_ns / 1000000.0, sum.mean_throughput_mb_s,
		     h->api->transport_name(sum.transport));
	}
	h->api->session_destroy(h->session);
	h->session = NULL;
	h->api = NULL;
	h->policy_mode = OBS_GPU_OFFLOAD_POLICY_AUTO;
}

static inline bool obs_gpu_offload_handle_is_active(const struct obs_gpu_offload_handle *h)
{
	return h && h->session && h->api;
}

static inline bool obs_gpu_offload_handle_record_transfer(struct obs_gpu_offload_handle *h, uint64_t pts_ns,
							  uint32_t width, uint32_t height, uint64_t frame_bytes,
							  uint64_t submitted_at_ns, uint64_t completed_at_ns)
{
	if (!h || !h->session || !h->api) {
		return false;
	}
	return h->api->session_record_transfer(h->session, pts_ns, width, height, frame_bytes, submitted_at_ns,
					       completed_at_ns);
}

static inline void obs_gpu_offload_handle_record_drop(struct obs_gpu_offload_handle *h, uint64_t now_ns)
{
	if (!h || !h->session || !h->api) {
		return;
	}
	h->api->session_record_drop(h->session, now_ns);
}

static inline bool obs_gpu_offload_handle_acquire_write(struct obs_gpu_offload_handle *h,
							struct obs_gpu_offload_write_result *out)
{
	if (!h || !h->session || !h->api) {
		return false;
	}
	return h->api->session_acquire_write(h->session, out);
}

static inline bool obs_gpu_offload_handle_commit_write(struct obs_gpu_offload_handle *h, uint32_t slot,
						       const struct obs_gpu_offload_frame_meta *meta)
{
	if (!h || !h->session || !h->api) {
		return false;
	}
	return h->api->session_commit_write(h->session, slot, meta);
}

static inline bool obs_gpu_offload_handle_acquire_read(struct obs_gpu_offload_handle *h, uint64_t completed_fence,
						       struct obs_gpu_offload_read_result *out)
{
	if (!h || !h->session || !h->api) {
		return false;
	}
	return h->api->session_acquire_read(h->session, completed_fence, out);
}

static inline bool obs_gpu_offload_handle_release_read(struct obs_gpu_offload_handle *h, uint32_t slot,
						       uint64_t completed_at_ns)
{
	if (!h || !h->session || !h->api) {
		return false;
	}
	return h->api->session_release_read(h->session, slot, completed_at_ns);
}

#ifdef __cplusplus
}
#endif
