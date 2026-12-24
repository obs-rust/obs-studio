/* Test-only stand-in for libpulse's <pulse/def.h>, for the
 * pulseaudio-stream-flags oracle (oracle/pulse_stream_flags.c), so cargo
 * test needs no libpulse headers.
 *
 * Where the real header is installed (GCC and Clang see it with
 * __has_include_next), it is used instead and nothing below is defined:
 * the oracle then reads libpulse's own values, and the Rust constants are
 * checked against those. Otherwise (MSVC, macOS, a runner without
 * libpulse-dev) the subset the oracle needs is defined here, with the values
 * libpulse has had since 0.9. */

#pragma once

#if defined(__GNUC__)
/* #include_next is a GNU extension; -Wpedantic would flag it here. */
#pragma GCC system_header
#endif

#if defined(__has_include_next)
#if __has_include_next(<pulse/def.h>)
#include_next <pulse/def.h>
#define OBS_ORACLE_PULSE_DEF_REAL 1
#endif
#endif

#ifndef OBS_ORACLE_PULSE_DEF_REAL
#include <stdint.h>

#define PA_INVALID_INDEX ((uint32_t)-1)

typedef enum pa_stream_flags {
	PA_STREAM_NOFLAGS = 0x0000U,
	PA_STREAM_START_CORKED = 0x0001U,
	PA_STREAM_INTERPOLATE_TIMING = 0x0002U,
	PA_STREAM_AUTO_TIMING_UPDATE = 0x0008U,
	PA_STREAM_DONT_MOVE = 0x0200U,
} pa_stream_flags_t;

typedef enum pa_subscription_event_type {
	PA_SUBSCRIPTION_EVENT_SINK = 0x0000U,
	PA_SUBSCRIPTION_EVENT_SOURCE = 0x0001U,
	PA_SUBSCRIPTION_EVENT_SINK_INPUT = 0x0002U,
	PA_SUBSCRIPTION_EVENT_FACILITY_MASK = 0x000FU,
	PA_SUBSCRIPTION_EVENT_NEW = 0x0000U,
	PA_SUBSCRIPTION_EVENT_CHANGE = 0x0010U,
	PA_SUBSCRIPTION_EVENT_REMOVE = 0x0020U,
	PA_SUBSCRIPTION_EVENT_TYPE_MASK = 0x0030U,
} pa_subscription_event_type_t;

typedef enum pa_context_state {
	PA_CONTEXT_UNCONNECTED,
	PA_CONTEXT_CONNECTING,
	PA_CONTEXT_AUTHORIZING,
	PA_CONTEXT_SETTING_NAME,
	PA_CONTEXT_READY,
	PA_CONTEXT_FAILED,
	PA_CONTEXT_TERMINATED,
} pa_context_state_t;

/* For the pulseaudio-wrapper oracle (oracle/pulse_wrapper.c) and its adapter
 * (oracle/pulse_wrapper_adapter.c). */
typedef enum pa_stream_state {
	PA_STREAM_UNCONNECTED,
	PA_STREAM_CREATING,
	PA_STREAM_READY,
	PA_STREAM_FAILED,
	PA_STREAM_TERMINATED
} pa_stream_state_t;

typedef enum pa_context_flags {
	PA_CONTEXT_NOFLAGS = 0x0000U,
	PA_CONTEXT_NOAUTOSPAWN = 0x0001U,
	PA_CONTEXT_NOFAIL = 0x0002U,
} pa_context_flags_t;

typedef enum pa_operation_state {
	PA_OPERATION_RUNNING,
	PA_OPERATION_DONE,
	PA_OPERATION_CANCELLED,
} pa_operation_state_t;

typedef enum pa_subscription_mask {
	PA_SUBSCRIPTION_MASK_NULL = 0x0000U,
	PA_SUBSCRIPTION_MASK_SINK = 0x0001U,
	PA_SUBSCRIPTION_MASK_SOURCE = 0x0002U,
	PA_SUBSCRIPTION_MASK_SINK_INPUT = 0x0004U,
	PA_SUBSCRIPTION_MASK_SOURCE_OUTPUT = 0x0008U,
	PA_SUBSCRIPTION_MASK_MODULE = 0x0010U,
	PA_SUBSCRIPTION_MASK_CLIENT = 0x0020U,
	PA_SUBSCRIPTION_MASK_SAMPLE_CACHE = 0x0040U,
	PA_SUBSCRIPTION_MASK_SERVER = 0x0080U,
	PA_SUBSCRIPTION_MASK_CARD = 0x0100U,
	PA_SUBSCRIPTION_MASK_ALL = 0x02FFU,
} pa_subscription_mask_t;

typedef struct pa_buffer_attr {
	uint32_t maxlength;
	uint32_t tlength;
	uint32_t prebuf;
	uint32_t minreq;
	uint32_t fragsize;
} pa_buffer_attr;

/* Only ever passed as NULL by the wrapper; <pulse/stream.h> names it. */
typedef uint32_t pa_volume_t;
typedef struct pa_cvolume {
	uint8_t channels;
	pa_volume_t values[32];
} pa_cvolume;

typedef enum pa_seek_mode {
	PA_SEEK_RELATIVE = 0,
	PA_SEEK_ABSOLUTE,
	PA_SEEK_RELATIVE_ON_READ,
	PA_SEEK_RELATIVE_END,
} pa_seek_mode_t;

/* For the pulseaudio-monitor-steps oracle (oracle/pulse_monitor_steps.c). */
static inline int PA_CONTEXT_IS_GOOD(pa_context_state_t x)
{
	return x == PA_CONTEXT_CONNECTING || x == PA_CONTEXT_AUTHORIZING || x == PA_CONTEXT_SETTING_NAME ||
	       x == PA_CONTEXT_READY;
}
#endif
