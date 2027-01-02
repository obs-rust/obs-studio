/* The original format callbacks of plugins/linux-pipewire/pipewire-audio.c.h
 * (legacy/linux-pipewire-audio-format.h), run on formats a test describes.
 *
 * This is built where PipeWire's headers are not installed, so it declares the
 * names the callbacks use. The format parser, the pod builder and the stream
 * call are stand-ins: the parser hands over the test's format, and the
 * buffer request the callback builds is recorded. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "obs.h"

/* spa/param/param.h, spa/param/audio/raw.h, spa/buffer/buffer.h: the values
 * are this file's own, the callbacks only compare and pass them on. */
enum {
	SPA_PARAM_Format = 1,
	SPA_PARAM_Buffers = 2,
	SPA_TYPE_OBJECT_ParamBuffers = 3,
	SPA_PARAM_BUFFERS_buffers = 4,
	SPA_PARAM_BUFFERS_blocks = 5,
	SPA_PARAM_BUFFERS_size = 6,
	SPA_PARAM_BUFFERS_stride = 7,
	SPA_PARAM_BUFFERS_dataType = 8,
	SPA_AUDIO_FORMAT_F32 = 9,
	SPA_AUDIO_FORMAT_F32P = 10,
	SPA_DATA_MemPtr = 1,
	SPA_DATA_MemFd = 2,
};

struct spa_pod;
struct pw_stream;

struct spa_audio_info_raw {
	uint32_t format;
	uint32_t flags;
	uint32_t rate;
	uint32_t channels;
};

/* pipewire-audio.c.h */
enum {
	PW_AUDIO_MAX_SERVER_QUANTUM = 8192,
};

/* A choice of a default, a minimum and a maximum. */
struct oracle_pw_range {
	int32_t def;
	int32_t min;
	int32_t max;
};

/* What a callback did: the state it stored and the buffers it asked for. */
struct oracle_pw_format {
	bool requested;
	bool planar;
	int64_t rate;
	int64_t channels;
	int64_t src_channels;
	struct oracle_pw_range buffers;
	int32_t blocks;
	struct oracle_pw_range size;
	int32_t stride;
	int32_t data_types;
};

static const struct spa_audio_info_raw *oracle_pw_info;
static struct oracle_pw_format *oracle_pw_result;

static int oracle_pw_format_parse(const struct spa_pod *param, struct spa_audio_info_raw *info)
{
	(void)param;
	if (!oracle_pw_info)
		return -1;
	*info = *oracle_pw_info;
	return 0;
}

/* spa/pod/builder.h */
struct spa_pod_builder {
	void *data;
	uint32_t size;
};

static const struct spa_pod *oracle_pw_request(struct spa_pod_builder *b, struct oracle_pw_range buffers,
					       int32_t blocks, struct oracle_pw_range size, int32_t stride,
					       int32_t data_types)
{
	(void)b;
	oracle_pw_result->requested = true;
	oracle_pw_result->buffers = buffers;
	oracle_pw_result->blocks = blocks;
	oracle_pw_result->size = size;
	oracle_pw_result->stride = stride;
	oracle_pw_result->data_types = data_types;
	return (const struct spa_pod *)b;
}

static int oracle_pw_update_params(struct pw_stream *stream, const struct spa_pod **params, uint32_t n_params)
{
	(void)stream;
	(void)params;
	(void)n_params;
	return 0;
}

#define SPA_POD_BUILDER_INIT(buffer, size) {(buffer), (size)}
#define SPA_POD_CHOICE_RANGE_Int(def, min, max) ((struct oracle_pw_range){(def), (min), (max)})
#define SPA_POD_CHOICE_FLAGS_Int(flags) (flags)
#define SPA_POD_Int(value) (value)
#define spa_pod_builder_add_object(b, type, id, k_buffers, buffers, k_blocks, blocks, k_size, size, k_stride, stride, \
				   k_types, types)                                                     \
	oracle_pw_request((b), buffers, blocks, size, stride, types)
#define spa_format_audio_raw_parse oracle_pw_format_parse
#define pw_stream_update_params oracle_pw_update_params

#undef os_atomic_set_bool
#undef os_atomic_set_long
#define os_atomic_set_bool(ptr, value) (*(ptr) = (value))
#define os_atomic_set_long(ptr, value) (*(ptr) = (value))

/* The fields of struct pw_audio_capture and struct pw_audio_output that the
 * callbacks use. */
struct pw_audio_capture {
	struct pw_stream *stream;
	uint32_t channels;
	struct spa_audio_info_raw negotiated;
	volatile bool negotiated_planar;
	volatile long negotiated_rate;
	volatile long negotiated_channels;
	volatile long negotiated_src_channels;
};

struct pw_audio_output {
	struct pw_stream *stream;
	uint32_t channels;
};

#include "../legacy/linux-pipewire-audio-format.h"

/* Runs the original capture callback of a capture configured for
 * `configured` channels on a format of `channels` at `rate`, F32P when
 * `planar`. */
void oracle_pipewire_audio_capture_format(uint32_t configured, uint32_t channels, uint32_t rate, bool planar,
					  struct oracle_pw_format *result);
void oracle_pipewire_audio_capture_format(uint32_t configured, uint32_t channels, uint32_t rate, bool planar,
					  struct oracle_pw_format *result)
{
	const struct spa_audio_info_raw info = {
		planar ? SPA_AUDIO_FORMAT_F32P : SPA_AUDIO_FORMAT_F32,
		0,
		rate,
		channels,
	};
	struct pw_audio_capture cap;

	memset(&cap, 0, sizeof(cap));
	memset(result, 0, sizeof(*result));
	cap.channels = configured;
	oracle_pw_info = &info;
	oracle_pw_result = result;
	pw_capture_on_param_changed(&cap, SPA_PARAM_Format, (const struct spa_pod *)&info);
	oracle_pw_info = NULL;
	oracle_pw_result = NULL;

	result->planar = cap.negotiated_planar;
	result->rate = (int64_t)cap.negotiated_rate;
	result->channels = (int64_t)cap.negotiated_channels;
	result->src_channels = (int64_t)cap.negotiated_src_channels;
}

/* Runs the original output callback of an output of `channels`. */
void oracle_pipewire_audio_output_format(uint32_t channels, struct oracle_pw_format *result);
void oracle_pipewire_audio_output_format(uint32_t channels, struct oracle_pw_format *result)
{
	struct pw_audio_output out;
	const struct spa_audio_info_raw info = {SPA_AUDIO_FORMAT_F32P, 0, 48000, channels};

	memset(&out, 0, sizeof(out));
	memset(result, 0, sizeof(*result));
	out.channels = channels;
	oracle_pw_result = result;
	pw_output_on_param_changed(&out, SPA_PARAM_Format, (const struct spa_pod *)&info);
	oracle_pw_result = NULL;
}
