#include "libobs/build/libobs.pch.h"

/* The versioned source type lookup obs_register_source_s() uses to refuse a
 * duplicate registration, and the hidden export the Lua source scripting
 * uses to disable and re-enable a source type it redefines. Moved verbatim
 * from obs-source.c.h (#6014). */

struct obs_source_info *get_source_info2(const char *unversioned_id, uint32_t ver)
{
	for (size_t i = 0; i < obs->source_types.num; i++) {
		struct obs_source_info *info = &obs->source_types.array[i];
		if (strcmp(info->unversioned_id, unversioned_id) == 0 && info->version == ver)
			return info;
	}

	return NULL;
}

/* hidden/undocumented export to allow source type redefinition for scripts */

EXPORT void obs_enable_source_type(const char *name, bool enable);
EXPORT void obs_enable_source_type(const char *name, bool enable)
{
	struct obs_source_info *info = get_source_info(name);
	if (!info)
		return;

	if (enable)
		info->output_flags &= ~(uint32_t)OBS_SOURCE_CAP_DISABLED;
	else
		info->output_flags |= OBS_SOURCE_CAP_DISABLED;
}
