/******************************************************************************
    Copyright (C) 2026 obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.
******************************************************************************/

/* Platform-neutral hardware-encoder Split-GPU offload loop helper (#6894).
 * Zero OS #ifdefs: shared across Windows (NVENC/QSV/AMF) and Linux
 * (VAAPI/NVENC) encoder plugins and tested directly in cmocka.
 *
 * When offload is disabled, `state->active` stays false and no ring, session,
 * or telemetry structure is allocated (strictly 0% idle overhead). */

#pragma once

#include <inttypes.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "obs-gpu-offload-session.h"
#include "util/platform.h"

#ifdef __cplusplus
extern "C" {
#endif

#define OBS_GPU_OFFLOAD_DEFAULT_RING_CAPACITY 3u

struct obs_gpu_offload_encoder_state {
	struct obs_gpu_offload_handle handle;
	uint32_t pixel_format;
	uint32_t width;
	uint32_t height;
	uint64_t frame_bytes;
	uint64_t next_fence;
	uint64_t frame_interval_ns;
	bool active;
};

static inline void obs_gpu_offload_format_luid_id(uint64_t luid, char *buf, size_t len, const char *fallback)
{
	if (!buf || len == 0) {
		return;
	}
	if (luid != 0ULL) {
		(void)snprintf(buf, len, "0x%" PRIx64, luid);
	} else {
		(void)snprintf(buf, len, "%s", (fallback && *fallback) ? fallback : "gpu");
	}
}

static inline uint32_t obs_gpu_offload_pixel_format_from_video(enum video_format fmt)
{
	switch (fmt) {
	case VIDEO_FORMAT_P010:
	case VIDEO_FORMAT_I010:
		return OBS_GPU_OFFLOAD_FORMAT_P010;
	case VIDEO_FORMAT_NV12:
		return OBS_GPU_OFFLOAD_FORMAT_NV12;
	case VIDEO_FORMAT_BGRA:
		return OBS_GPU_OFFLOAD_FORMAT_BGRA8;
	default:
		return OBS_GPU_OFFLOAD_FORMAT_RGBA8;
	}
}

static inline uint64_t obs_gpu_offload_frame_bytes(uint32_t pixel_format, uint32_t width, uint32_t height)
{
	const uint64_t pixels = (uint64_t)width * (uint64_t)height;
	switch (pixel_format) {
	case OBS_GPU_OFFLOAD_FORMAT_NV12:
		return (pixels * 3ULL) / 2ULL;
	case OBS_GPU_OFFLOAD_FORMAT_P010:
		return pixels * 3ULL;
	case OBS_GPU_OFFLOAD_FORMAT_RGBA16F:
		return pixels * 8ULL;
	case OBS_GPU_OFFLOAD_FORMAT_RGBA8:
	case OBS_GPU_OFFLOAD_FORMAT_BGRA8:
	case OBS_GPU_OFFLOAD_FORMAT_R10G10B10A2:
	default:
		return pixels * 4ULL;
	}
}

static inline uint32_t obs_gpu_offload_resolve_format(const struct obs_gpu_offload_api *api, uint32_t width,
						      uint32_t height, double fps, bool hdr, const char *policy_str,
						      uint32_t fallback_format)
{
	if (!api || !api->select_format || width == 0 || height == 0) {
		return fallback_format;
	}
	const uint32_t policy_mode = api->parse_policy_mode ? api->parse_policy_mode(policy_str)
							    : (uint32_t)OBS_GPU_OFFLOAD_POLICY_AUTO;
	struct obs_gpu_offload_format_decision decision;
	memset(&decision, 0, sizeof(decision));
	if (api->select_format(width, height, fps > 0.0 ? fps : 60.0, hdr, 90u, 4u, 8u, false, policy_mode,
			       &decision)) {
		return decision.transfer_format;
	}
	return fallback_format;
}

static inline bool obs_gpu_offload_encoder_start_with_format(struct obs_gpu_offload_encoder_state *st, const char *tag,
							     const char *source_adapter_id, const char *dest_adapter_id,
							     uint32_t transport, uint32_t width, uint32_t height,
							     double fps, uint32_t pixel_format, const char *policy_str,
							     uint32_t ring_capacity)
{
	if (!st) {
		return false;
	}
	memset(st, 0, sizeof(*st));

	struct obs_gpu_offload_session_config cfg;
	memset(&cfg, 0, sizeof(cfg));
	cfg.source_adapter_id = source_adapter_id;
	cfg.dest_adapter_id = dest_adapter_id;
	cfg.transport = transport;
	cfg.pixel_format = pixel_format;
	cfg.ring_capacity = ring_capacity ? ring_capacity : OBS_GPU_OFFLOAD_DEFAULT_RING_CAPACITY;
	cfg.publish_interval_ns = 0ULL; /* default 250 ms (4 Hz) */

	if (!obs_gpu_offload_handle_start(&st->handle, tag, &cfg, policy_str)) {
		return false;
	}

	st->pixel_format = pixel_format;
	st->width = width;
	st->height = height;
	st->frame_bytes = obs_gpu_offload_frame_bytes(pixel_format, width, height);
	st->next_fence = 1ULL;
	st->frame_interval_ns = (fps > 0.0) ? (uint64_t)(1000000000.0 / fps) : 16666667ULL;
	st->active = true;
	return true;
}

static inline bool obs_gpu_offload_encoder_start(struct obs_gpu_offload_encoder_state *st, const char *tag,
						 const char *source_adapter_id, const char *dest_adapter_id,
						 uint32_t transport, uint32_t width, uint32_t height, double fps,
						 bool hdr, const char *policy_str, uint32_t ring_capacity)
{
	if (!st) {
		return false;
	}
	const struct obs_gpu_offload_api *api = obs_gpu_offload_get_api();
	if (!api) {
		return false;
	}

	const uint32_t fallback_fmt = hdr ? OBS_GPU_OFFLOAD_FORMAT_P010 : OBS_GPU_OFFLOAD_FORMAT_NV12;
	const uint32_t chosen_fmt =
		obs_gpu_offload_resolve_format(api, width, height, fps, hdr, policy_str, fallback_fmt);

	return obs_gpu_offload_encoder_start_with_format(st, tag, source_adapter_id, dest_adapter_id, transport, width,
							 height, fps, chosen_fmt, policy_str, ring_capacity);
}

static inline uint32_t obs_gpu_offload_encoder_sync_skipped_frames(struct obs_gpu_offload_encoder_state *st,
								   uint32_t total_skipped, uint32_t *last_skipped,
								   uint64_t now_ns)
{
	if (!st || !st->active || !last_skipped) {
		return 0u;
	}
	if (total_skipped <= *last_skipped) {
		*last_skipped = total_skipped;
		return 0u;
	}
	const uint32_t delta = total_skipped - *last_skipped;
	*last_skipped = total_skipped;
	for (uint32_t i = 0; i < delta; i++) {
		obs_gpu_offload_handle_record_drop(&st->handle, now_ns);
	}
	return delta;
}

static inline void obs_gpu_offload_encoder_stop(struct obs_gpu_offload_encoder_state *st, const char *tag)
{
	if (!st || !st->active) {
		return;
	}
	obs_gpu_offload_handle_stop(&st->handle, tag);
	memset(st, 0, sizeof(*st));
}

static inline bool obs_gpu_offload_encoder_begin_transfer(struct obs_gpu_offload_encoder_state *st, int64_t pts,
							  uint64_t shared_handle_id, uint64_t submitted_at_ns,
							  uint32_t *out_slot, uint64_t *out_fence)
{
	if (!st || !st->active) {
		return false;
	}
	struct obs_gpu_offload_write_result wr;
	memset(&wr, 0, sizeof(wr));
	if (!obs_gpu_offload_handle_acquire_write(&st->handle, &wr) || !wr.ok) {
		return false;
	}

	const uint64_t fence = st->next_fence++;
	struct obs_gpu_offload_frame_meta meta;
	memset(&meta, 0, sizeof(meta));
	meta.pts_ns = (pts >= 0) ? ((uint64_t)pts * st->frame_interval_ns) : fence * st->frame_interval_ns;
	meta.width = st->width;
	meta.height = st->height;
	meta.pixel_format = st->pixel_format;
	meta.frame_bytes = st->frame_bytes;
	meta.submitted_at_ns = submitted_at_ns;
	meta.fence_value = fence;
	meta.shared_handle_id = shared_handle_id;

	if (!obs_gpu_offload_handle_commit_write(&st->handle, wr.slot, &meta)) {
		if (st->handle.api && st->handle.api->session_cancel_write) {
			st->handle.api->session_cancel_write(st->handle.session, wr.slot);
		}
		return false;
	}
	if (out_slot) {
		*out_slot = wr.slot;
	}
	if (out_fence) {
		*out_fence = fence;
	}
	return true;
}

static inline bool obs_gpu_offload_encoder_complete_transfer(struct obs_gpu_offload_encoder_state *st,
							     uint64_t completed_fence, uint64_t completed_at_ns)
{
	if (!st || !st->active) {
		return false;
	}
	struct obs_gpu_offload_read_result rr;
	memset(&rr, 0, sizeof(rr));
	if (!obs_gpu_offload_handle_acquire_read(&st->handle, completed_fence, &rr) || !rr.ok) {
		return false;
	}
	return obs_gpu_offload_handle_release_read(&st->handle, rr.slot, completed_at_ns);
}

static inline void obs_gpu_offload_encoder_drop_frame(struct obs_gpu_offload_encoder_state *st, uint64_t now_ns)
{
	if (!st || !st->active) {
		return;
	}
	obs_gpu_offload_handle_record_drop(&st->handle, now_ns);
}

#ifdef __cplusplus
}
#endif
