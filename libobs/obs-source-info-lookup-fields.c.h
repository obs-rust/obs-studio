#include "libobs/build/libobs.pch.h"

/* Private view of the core's source type registry for the Rust
 * get_source_info, get_source_info2 and obs_enable_source_type: the entry
 * count, an entry's address, its ID, unversioned ID and version, and its
 * output flags. Rust never reads struct obs_source_info's layout. */
size_t obs_source_info_lookup_count(void)
{
	return obs_core_texture_activity_core()->source_types.num;
}

struct obs_source_info *obs_source_info_lookup_entry(size_t index)
{
	return &obs_core_texture_activity_core()->source_types.array[index];
}

const char *obs_source_info_lookup_id(const struct obs_source_info *info)
{
	return info->id;
}

const char *obs_source_info_lookup_unversioned_id(const struct obs_source_info *info)
{
	return info->unversioned_id;
}

uint32_t obs_source_info_lookup_version(const struct obs_source_info *info)
{
	return info->version;
}

uint32_t obs_source_info_lookup_output_flags(const struct obs_source_info *info)
{
	return info->output_flags;
}

void obs_source_info_lookup_set_output_flags(struct obs_source_info *info, uint32_t flags)
{
	info->output_flags = flags;
}
