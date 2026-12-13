#pragma once

/* Virtual Camera audio on Windows (obs-rust/obs-studio#3183, #6436): the
 * portable part of routing a mix track to a virtual audio cable and selecting
 * the Virtual Microphone backend ("auto" -> WASAPI Low-Latency / ASIO /
 * WASAPI Legacy). No Windows headers, so the cmocka test runs on every host. */

#include <stdbool.h>
#include <stddef.h>
#include <string.h>

enum vmic_win_backend {
	VMIC_WIN_BACKEND_WASAPI_LOW_LATENCY = 0,
	VMIC_WIN_BACKEND_ASIO = 1,
	VMIC_WIN_BACKEND_WASAPI_LEGACY = 2,
};

static inline enum vmic_win_backend vmic_win_resolve_backend(const char *configured, bool has_iaudioclient3,
							     bool has_asio, bool target_is_asio)
{
	if (configured && strcmp(configured, "wasapi_legacy") == 0) {
		return VMIC_WIN_BACKEND_WASAPI_LEGACY;
	}
	if (configured && strcmp(configured, "asio") == 0) {
		return has_asio ? VMIC_WIN_BACKEND_ASIO
				: (has_iaudioclient3 ? VMIC_WIN_BACKEND_WASAPI_LOW_LATENCY
						     : VMIC_WIN_BACKEND_WASAPI_LEGACY);
	}
	if (configured && strcmp(configured, "wasapi_low_latency") == 0) {
		return has_iaudioclient3 ? VMIC_WIN_BACKEND_WASAPI_LOW_LATENCY : VMIC_WIN_BACKEND_WASAPI_LEGACY;
	}
	/* "auto" / "default" / empty */
	if (target_is_asio && has_asio) {
		return VMIC_WIN_BACKEND_ASIO;
	}
	if (has_iaudioclient3) {
		return VMIC_WIN_BACKEND_WASAPI_LOW_LATENCY;
	}
	return VMIC_WIN_BACKEND_WASAPI_LEGACY;
}

static inline const char *vmic_win_backend_name(enum vmic_win_backend backend)
{
	switch (backend) {
	case VMIC_WIN_BACKEND_WASAPI_LOW_LATENCY:
		return "wasapi_low_latency";
	case VMIC_WIN_BACKEND_ASIO:
		return "asio";
	case VMIC_WIN_BACKEND_WASAPI_LEGACY:
	default:
		return "wasapi_legacy";
	}
}

/* Render endpoints that a meeting app lists as a microphone. */
static const char *const vmic_route_cables[] = {"CABLE Input", "VoiceMeeter Input"};

/* The endpoint id to render to: the saved id when it is still present,
 * otherwise the first known virtual cable, otherwise NULL (video only). */
static inline const char *vmic_route_pick(const char *saved, const char *const *names, const char *const *ids,
					  size_t count)
{
	if (saved && *saved) {
		for (size_t i = 0; i < count; i++) {
			if (strcmp(ids[i], saved) == 0) {
				return ids[i];
			}
		}
	}
	for (size_t c = 0; c < sizeof(vmic_route_cables) / sizeof(vmic_route_cables[0]); c++) {
		for (size_t i = 0; i < count; i++) {
			if (strncmp(names[i], vmic_route_cables[c], strlen(vmic_route_cables[c])) == 0) {
				return ids[i];
			}
		}
	}
	return NULL;
}

/* Interleaved float samples between the audio thread and the render thread.
 * A packet that does not fit is dropped whole, so channels never shift.
 * Uses contiguous two-segment memcpy instead of per-sample modulo indexing. */
struct vmic_ring {
	float *buf;
	size_t cap;
	size_t head;
	size_t len;
};

static inline bool vmic_ring_push(struct vmic_ring *r, const float *data, size_t n)
{
	if (n > r->cap - r->len) {
		return false;
	}
	if (n == 0) {
		return true;
	}
	size_t tail = (r->head + r->len) % r->cap;
	size_t first = r->cap - tail;
	if (first > n) {
		first = n;
	}
	memcpy(r->buf + tail, data, first * sizeof(float));
	if (n > first) {
		memcpy(r->buf, data + first, (n - first) * sizeof(float));
	}
	r->len += n;
	return true;
}

static inline size_t vmic_ring_pop(struct vmic_ring *r, float *out, size_t max)
{
	size_t n = max < r->len ? max : r->len;
	if (n == 0) {
		return 0;
	}
	size_t first = r->cap - r->head;
	if (first > n) {
		first = n;
	}
	memcpy(out, r->buf + r->head, first * sizeof(float));
	if (n > first) {
		memcpy(out + first, r->buf, (n - first) * sizeof(float));
	}
	r->head = (r->head + n) % r->cap;
	r->len -= n;
	return n;
}
