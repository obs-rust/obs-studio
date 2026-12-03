#include "libobs/build/libobs.pch.h"

/* Private view of the core's registered output types for
 * obs_enum_output_types_with_protocol(). Each accessor re-reads
 * obs->output_types, so a darray realloc inside an enumeration callback never
 * leaves a pointer held across the call. Rust never reads struct
 * obs_output_info's layout. */
size_t obs_output_enum_types_with_protocol_count(void);
size_t obs_output_enum_types_with_protocol_count(void)
{
	return obs_core_texture_activity_core()->output_types.num;
}

uint32_t obs_output_enum_types_with_protocol_flags(size_t index);
uint32_t obs_output_enum_types_with_protocol_flags(size_t index)
{
	return obs_core_texture_activity_core()->output_types.array[index].flags;
}

const char *obs_output_enum_types_with_protocol_protocols(size_t index);
const char *obs_output_enum_types_with_protocol_protocols(size_t index)
{
	return obs_core_texture_activity_core()->output_types.array[index].protocols;
}

const char *obs_output_enum_types_with_protocol_id(size_t index);
const char *obs_output_enum_types_with_protocol_id(size_t index)
{
	return obs_core_texture_activity_core()->output_types.array[index].id;
}
