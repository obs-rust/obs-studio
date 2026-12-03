/* Tier 3: the unchanged extracted obs_output_get_video_conversion() over a
 * real struct obs_output, against the Rust shim. Its dependencies stay
 * original C: the flag helpers come from the support file, the private
 * layout and writes from the production field adapter, and the plan from the
 * ported obs_output_conversion_plan().
 *
 * The probe runs both getters from the same starting fields, records the
 * returned pointer, every conversion field, the bytes outside them and every
 * warning, and reports the first difference. The C call's own name ("oracle_obs_output_get_video_conversion")
 * is stripped from its diagnostics so both sides compare on the function name
 * the public API uses. */
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "obs-internal.h"
#include "obs-output-video-checks.h"

#include "output-get-video-conversion-support.inc"
#include "output-get-video-conversion-fields.inc"

const struct video_scale_info *oracle_obs_output_get_video_conversion(struct obs_output *output);

#define obs_output_get_video_conversion oracle_obs_output_get_video_conversion
#include "output-get-video-conversion.inc"
#undef obs_output_get_video_conversion

struct output_conversion_fixture {
	struct obs_output output;
	struct obs_output initial;
};

void *oracle_output_conversion_new(uint32_t flags, video_t *video, bool set, int format, int colorspace, int range,
				   uint32_t width, uint32_t height, uint32_t scaled_width, uint32_t scaled_height);
void *oracle_output_conversion_new(uint32_t flags, video_t *video, bool set, int format, int colorspace, int range,
				   uint32_t width, uint32_t height, uint32_t scaled_width, uint32_t scaled_height)
{
	struct output_conversion_fixture *f = calloc(1, sizeof(*f));
	if (!f)
		return NULL;
	f->output.context.name = "conversion-output";
	f->output.info.flags = flags;
	f->output.video = video;
	f->output.video_conversion_set = set;
	f->output.video_conversion.format = (enum video_format)format;
	f->output.video_conversion.width = width;
	f->output.video_conversion.height = height;
	f->output.video_conversion.range = (enum video_range_type)range;
	f->output.video_conversion.colorspace = (enum video_colorspace)colorspace;
	f->output.scaled_width = scaled_width;
	f->output.scaled_height = scaled_height;
	f->initial = f->output;
	return f;
}

void oracle_output_conversion_free(void *handle);
void oracle_output_conversion_free(void *handle)
{
	free(handle);
}

struct output_conversion_log {
	unsigned count;
	int level;
	char message[256];
};

#if defined(__GNUC__) || defined(__clang__)
static void output_conversion_capture(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void output_conversion_capture(int level, const char *format, va_list args, void *param)
{
	struct output_conversion_log *log = param;
	log->count++;
	log->level = level;
	vsnprintf(log->message, sizeof(log->message), format, args);
	char *prefix = strstr(log->message, "oracle_obs_output_get_video_conversion");
	if (prefix)
		memmove(prefix, prefix + strlen("oracle_"), strlen(prefix + strlen("oracle_")) + 1);
}

static bool output_conversion_outside_unchanged(const struct obs_output *after, const struct obs_output *initial)
{
	size_t offset = offsetof(struct obs_output, video_conversion);
	size_t size = sizeof(after->video_conversion);
	if (memcmp(after, initial, offset) != 0)
		return false;
	return memcmp((const char *)after + offset + size, (const char *)initial + offset + size,
		      sizeof(*after) - offset - size) == 0;
}

static bool output_conversion_fields_equal(const struct video_scale_info *a, const struct video_scale_info *b)
{
	/* Compared field by field: the struct's padding bytes are not part of the
	 * contract and are left unspecified. */
	return a->format == b->format && a->width == b->width && a->height == b->height && a->range == b->range &&
	       a->colorspace == b->colorspace;
}

static bool output_conversion_same_log(const struct output_conversion_log *a, const struct output_conversion_log *b)
{
	return a->count == b->count && a->level == b->level && strcmp(a->message, b->message) == 0;
}

typedef const struct video_scale_info *(*output_conversion_getter)(obs_output_t *);
typedef void (*output_conversion_get_log)(log_handler_t *, void **);
typedef void (*output_conversion_set_log)(log_handler_t, void *);

bool oracle_output_conversion_probe(void *handle, output_conversion_getter getter, output_conversion_get_log get_log,
				    output_conversion_set_log set_log, char *message, size_t message_size);
bool oracle_output_conversion_probe(void *handle, output_conversion_getter getter, output_conversion_get_log get_log,
				    output_conversion_set_log set_log, char *message, size_t message_size)
{
	struct output_conversion_fixture *f = handle;
	const struct video_scale_info *field = &f->output.video_conversion;
	log_handler_t old_handler;
	void *old_param;
	get_log(&old_handler, &old_param);

	struct output_conversion_log rust_log = {0};
	struct output_conversion_log c_log = {0};
	struct obs_output rust_after;
	struct obs_output c_after;
	const struct video_scale_info *rust;
	const struct video_scale_info *c;

	set_log(output_conversion_capture, &rust_log);
	rust = getter(&f->output);
	set_log(old_handler, old_param);
	rust_after = f->output;

	/* Only the conversion fields are the getters' to write; put them back so
	 * the C starts from the same fields the Rust did. */
	f->output.video_conversion = f->initial.video_conversion;

	set_log(output_conversion_capture, &c_log);
	c = oracle_obs_output_get_video_conversion(&f->output);
	set_log(old_handler, old_param);
	c_after = f->output;

	const char *why = NULL;
	if (rust && rust != field)
		why = "rust returned a copy, not the output's video_conversion";
	else if (c && c != field)
		why = "original C did not return the output's video_conversion";
	else if ((rust == NULL) != (c == NULL))
		why = "the ports disagree on NULL";
	else if (!output_conversion_fields_equal(&rust_after.video_conversion, &c_after.video_conversion))
		why = "the conversions differ";
	else if (!output_conversion_outside_unchanged(&rust_after, &f->initial))
		why = "rust wrote outside video_conversion";
	else if (!output_conversion_outside_unchanged(&c_after, &f->initial))
		why = "original C wrote outside video_conversion";
	else if (!output_conversion_same_log(&rust_log, &c_log))
		why = "the warnings differ";

	if (!why)
		return true;
	snprintf(message, message_size,
		 "flags 0x%x, video %s, set %d, stored %d/%d %ux%u, scaled %ux%u: %s, "
		 "rust log %u@%d \"%s\", C log %u@%d \"%s\"",
		 f->initial.info.flags, f->initial.video ? "yes" : "none", f->initial.video_conversion_set,
		 (int)f->initial.video_conversion.format, (int)f->initial.video_conversion.colorspace,
		 f->initial.video_conversion.width, f->initial.video_conversion.height, f->initial.scaled_width,
		 f->initial.scaled_height, why, rust_log.count, rust_log.level, rust_log.message, c_log.count,
		 c_log.level, c_log.message);
	return false;
}
