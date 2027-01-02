/* The original build_format() and build_format_params() of
 * plugins/linux-pipewire/pipewire.c.h (legacy/linux-pipewire-format-params.h),
 * run on a format list a test hands in.
 *
 * This is built where PipeWire's headers are not installed, so it declares
 * the struct fields the original reads, and its pod builder records what
 * each param gets instead of writing pods: the format, the modifiers of the
 * choice and the two ranges. */
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "obs.h"
#include "util/darray.h"

/* The fields of pipewire.c.h's structs that the original reads. */
struct obs_pw_version {
	int major;
	int minor;
	int micro;
};

struct spa_fraction {
	uint32_t num;
	uint32_t denom;
};

struct spa_rectangle {
	uint32_t width;
	uint32_t height;
};

#define SPA_FRACTION(n, d) ((struct spa_fraction){(n), (d)})
#define SPA_RECTANGLE(w, h) ((struct spa_rectangle){(w), (h)})

struct format_info {
	uint32_t spa_format;
	uint32_t drm_format;
	DARRAY(uint64_t) modifiers;
};

typedef struct {
	struct obs_pw_version server_version;
} obs_pipewire;

typedef struct {
	obs_pipewire *obs_pw;
	struct obs_video_info video_info;
	DARRAY(struct format_info) format_info;

	struct {
		struct spa_rectangle rect;
		bool set;
	} resolution;

	struct {
		struct spa_fraction fraction;
		bool set;
	} framerate;
} obs_pipewire_stream;

/* The version check of the same file (legacy/linux-pipewire-video-view.h). */
static bool obs_pipewire_version_at_least(const struct obs_pw_version *pw_version, int major, int minor, int micro)
{
	if (pw_version->major != major)
		return pw_version->major > major;
	if (pw_version->minor != minor)
		return pw_version->minor > minor;
	return pw_version->micro >= micro;
}

/* plugins/linux-pipewire/pipewire-offload.h, as it was. */
static inline uint64_t obs_pw_preferred_modifier(const uint64_t *modifiers, size_t count, bool cross_gpu_compositing)
{
	if (!modifiers || count == 0)
		return 0x00ffffffffffffffULL;
	if (cross_gpu_compositing) {
		for (size_t i = 0; i < count; i++) {
			if (modifiers[i] == 0)
				return 0;
		}
	}
	return modifiers[0];
}

/* What one param got. */
#define ORACLE_PW_MAX_MODIFIERS 64

struct spa_pod {
	uint32_t size;
	uint32_t type;
};

struct oracle_pw_param {
	struct spa_pod pod;
	uint32_t format;
	uint32_t n_modifiers;
	uint64_t modifiers[ORACLE_PW_MAX_MODIFIERS];
	struct spa_rectangle size[3];
	struct spa_fraction framerate[3];
};

/* spa/pod/builder.h: records the params into `params`. */
struct spa_pod_builder {
	struct oracle_pw_param *params;
	uint32_t n;
};

struct spa_pod_frame {
	bool choice;
};

enum {
	SPA_TYPE_OBJECT_Format,
	SPA_PARAM_EnumFormat,
	SPA_MEDIA_TYPE_video,
	SPA_MEDIA_SUBTYPE_raw,
	SPA_POD_PROP_FLAG_MANDATORY = 1,
	SPA_POD_PROP_FLAG_DONT_FIXATE = 2,
	SPA_CHOICE_Enum = 0,
};

enum {
	SPA_FORMAT_mediaType = 1,
	SPA_FORMAT_mediaSubtype,
	SPA_FORMAT_VIDEO_format,
	SPA_FORMAT_VIDEO_modifier,
	SPA_FORMAT_VIDEO_size,
	SPA_FORMAT_VIDEO_framerate,
};

/* The values of a spa_pod_builder_add() prop: a tag, then the value or the
 * three pointers of a range. */
#define SPA_POD_Id(v) 'I', (uint32_t)(v)
#define SPA_POD_CHOICE_RANGE_Rectangle(def, min, max) 'R', (def), (min), (max)
#define SPA_POD_CHOICE_RANGE_Fraction(def, min, max) 'F', (def), (min), (max)

static struct oracle_pw_param *oracle_pw_current(struct spa_pod_builder *b)
{
	return &b->params[b->n];
}

static void spa_pod_builder_push_object(struct spa_pod_builder *b, struct spa_pod_frame *frame, uint32_t type,
					uint32_t id)
{
	(void)type;
	(void)id;
	frame->choice = false;
	memset(oracle_pw_current(b), 0, sizeof(struct oracle_pw_param));
}

static void spa_pod_builder_push_choice(struct spa_pod_builder *b, struct spa_pod_frame *frame, uint32_t type,
					uint32_t flags)
{
	(void)b;
	(void)type;
	(void)flags;
	frame->choice = true;
}

static void spa_pod_builder_prop(struct spa_pod_builder *b, uint32_t key, uint32_t flags)
{
	(void)b;
	(void)key;
	(void)flags;
}

static void spa_pod_builder_long(struct spa_pod_builder *b, int64_t value)
{
	struct oracle_pw_param *param = oracle_pw_current(b);
	if (param->n_modifiers < ORACLE_PW_MAX_MODIFIERS)
		param->modifiers[param->n_modifiers] = (uint64_t)value;
	param->n_modifiers++;
}

static void spa_pod_builder_add(struct spa_pod_builder *b, ...)
{
	struct oracle_pw_param *param = oracle_pw_current(b);
	va_list args;
	uint32_t key;

	va_start(args, b);
	while ((key = va_arg(args, uint32_t)) != 0) {
		int tag = va_arg(args, int);
		if (tag == 'I') {
			uint32_t value = va_arg(args, uint32_t);
			if (key == SPA_FORMAT_VIDEO_format)
				param->format = value;
		} else if (tag == 'R') {
			for (int i = 0; i < 3; i++)
				param->size[i] = *va_arg(args, const struct spa_rectangle *);
		} else {
			for (int i = 0; i < 3; i++)
				param->framerate[i] = *va_arg(args, const struct spa_fraction *);
		}
	}
	va_end(args);
}

static struct spa_pod *spa_pod_builder_pop(struct spa_pod_builder *b, struct spa_pod_frame *frame)
{
	if (frame->choice)
		return NULL;
	return &b->params[b->n++].pod;
}

#undef blog
#define blog(level, ...) ((void)(level))

#include "../legacy/linux-pipewire-format-params.h"

/* The stream a test asks for, as obs_linux_pipewire::format_params::Request
 * lays it out. */
struct oracle_pw_format_request {
	bool framerate_set;
	struct spa_fraction framerate;
	bool resolution_set;
	struct spa_rectangle resolution;
	struct spa_fraction video_fps;
	struct spa_rectangle video_output;
};

/* What one param got: the format's index in the list, the modifiers of its
 * choice (the preferred one first) and the ranges. */
struct oracle_pw_format_param {
	uint32_t format;
	uint32_t n_modifiers;
	uint64_t modifiers[ORACLE_PW_MAX_MODIFIERS];
	struct spa_rectangle size[3];
	struct spa_fraction framerate[3];
};

/* Runs build_format_params() on `n_formats` formats, format i with
 * `counts[i]` modifiers (i * 1000 + j), and writes each param it built to
 * `out` (room for 2 * n_formats). Returns how many, or UINT32_MAX when it
 * built none. Counts are at most ORACLE_PW_MAX_MODIFIERS - 1. */
uint32_t oracle_pipewire_format_params(const struct oracle_pw_format_request *request, const size_t *counts,
				       uint32_t n_formats, const struct obs_pw_version *server,
				       struct oracle_pw_format_param *out);
uint32_t oracle_pipewire_format_params(const struct oracle_pw_format_request *request, const size_t *counts,
				       uint32_t n_formats, const struct obs_pw_version *server,
				       struct oracle_pw_format_param *out)
{
	obs_pipewire obs_pw = {.server_version = *server};
	obs_pipewire_stream stream = {.obs_pw = &obs_pw};
	struct oracle_pw_param *recorded = bzalloc((2 * n_formats + 1) * sizeof(*recorded));
	struct spa_pod_builder builder = {.params = recorded};
	const struct spa_pod **params = NULL;
	uint32_t n_params = 0;
	uint32_t result = UINT32_MAX;

	stream.framerate.set = request->framerate_set;
	stream.framerate.fraction = request->framerate;
	stream.resolution.set = request->resolution_set;
	stream.resolution.rect = request->resolution;
	stream.video_info.fps_num = request->video_fps.num;
	stream.video_info.fps_den = request->video_fps.denom;
	stream.video_info.output_width = request->video_output.width;
	stream.video_info.output_height = request->video_output.height;

	da_init(stream.format_info);
	for (uint32_t i = 0; i < n_formats; i++) {
		struct format_info *info = da_push_back_new(stream.format_info);
		da_init(info->modifiers);
		info->spa_format = 100 + i;
		for (size_t j = 0; j < counts[i]; j++) {
			uint64_t modifier = (uint64_t)i * 1000 + j;
			da_push_back(info->modifiers, &modifier);
		}
	}

	if (build_format_params(&stream, &builder, &params, &n_params)) {
		for (uint32_t i = 0; i < n_params; i++) {
			const struct oracle_pw_param *param = (const struct oracle_pw_param *)params[i];
			out[i].format = param->format - 100;
			out[i].n_modifiers = param->n_modifiers;
			memcpy(out[i].modifiers, param->modifiers, sizeof(out[i].modifiers));
			memcpy(out[i].size, param->size, sizeof(out[i].size));
			memcpy(out[i].framerate, param->framerate, sizeof(out[i].framerate));
		}
		result = n_params;
	}

	bfree(params);
	for (size_t i = 0; i < stream.format_info.num; i++)
		da_free(stream.format_info.array[i].modifiers);
	da_free(stream.format_info);
	bfree(recorded);
	return result;
}
