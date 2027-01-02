/* The original drm_format_available() and remove_modifier_from_format() of
 * plugins/linux-pipewire/pipewire.c.h (legacy/linux-pipewire-modifiers.h),
 * run on a modifier list a test hands in.
 *
 * This is built where PipeWire's headers are not installed, so it declares
 * the struct fields the original reads. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "util/darray.h"

/* The fields of pipewire.c.h's structs that the original reads. */
struct obs_pw_version {
	int major;
	int minor;
	int micro;
};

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
	DARRAY(struct format_info) format_info;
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

#include "../legacy/linux-pipewire-modifiers.h"

bool oracle_pipewire_drm_format_available(uint32_t drm_format, uint32_t *drm_formats, size_t n_drm_formats);
bool oracle_pipewire_drm_format_available(uint32_t drm_format, uint32_t *drm_formats, size_t n_drm_formats)
{
	return drm_format_available(drm_format, drm_formats, n_drm_formats);
}

/* Runs remove_modifier_from_format() on a stream of two formats: `spa_format`
 * with the `n` modifiers at `modifiers`, and another format with the same
 * list, which must stay as it is. The first list is written back to
 * `modifiers`; the return value is its new length, or SIZE_MAX when the
 * other format's list changed. The original asserts on, and corrupts, a list
 * of fewer than two modifiers from a server before 0.3.40: callers pass at
 * least two then. */
size_t oracle_pipewire_modifiers_remove(uint64_t *modifiers, size_t n, uint64_t modifier,
					const struct obs_pw_version *server);
size_t oracle_pipewire_modifiers_remove(uint64_t *modifiers, size_t n, uint64_t modifier,
					const struct obs_pw_version *server)
{
	obs_pipewire obs_pw = {.server_version = *server};
	obs_pipewire_stream stream = {.obs_pw = &obs_pw};
	const uint32_t spa_format = 8; /* SPA_VIDEO_FORMAT_BGRx */
	size_t kept;
	bool other_same;

	da_init(stream.format_info);
	for (uint32_t i = 0; i < 2; i++) {
		struct format_info *info = da_push_back_new(stream.format_info);
		da_init(info->modifiers);
		info->spa_format = spa_format + i;
		da_push_back_array(info->modifiers, modifiers, n);
	}

	remove_modifier_from_format(&stream, spa_format, modifier);

	const struct format_info *other = &stream.format_info.array[1];
	other_same = other->modifiers.num == n &&
		     (!n || memcmp(other->modifiers.array, modifiers, n * sizeof(*modifiers)) == 0);

	kept = stream.format_info.array[0].modifiers.num;
	if (kept)
		memcpy(modifiers, stream.format_info.array[0].modifiers.array, kept * sizeof(*modifiers));

	for (size_t i = 0; i < stream.format_info.num; i++)
		da_free(stream.format_info.array[i].modifiers);
	da_free(stream.format_info);
	return other_same ? kept : SIZE_MAX;
}
