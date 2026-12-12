#include "libobs/build/libobs.pch.h"

/* Private view of the core's encoder and output type registries for the
 * Rust find_encoder and find_output (obs-output::info_lookup): each
 * registry's entry count, an entry's address and its ID. Rust never reads
 * the layout of struct obs_encoder_info or struct obs_output_info. */
size_t obs_encoder_info_lookup_count(void);
size_t obs_encoder_info_lookup_count(void)
{
	return obs->encoder_types.num;
}

struct obs_encoder_info *obs_encoder_info_lookup_entry(size_t index);
struct obs_encoder_info *obs_encoder_info_lookup_entry(size_t index)
{
	return obs->encoder_types.array + index;
}

const char *obs_encoder_info_lookup_id(const struct obs_encoder_info *info);
const char *obs_encoder_info_lookup_id(const struct obs_encoder_info *info)
{
	return info->id;
}

size_t obs_output_info_lookup_count(void);
size_t obs_output_info_lookup_count(void)
{
	return obs->output_types.num;
}

const struct obs_output_info *obs_output_info_lookup_entry(size_t index);
const struct obs_output_info *obs_output_info_lookup_entry(size_t index)
{
	return obs->output_types.array + index;
}

const char *obs_output_info_lookup_id(const struct obs_output_info *info);
const char *obs_output_info_lookup_id(const struct obs_output_info *info)
{
	return info->id;
}
