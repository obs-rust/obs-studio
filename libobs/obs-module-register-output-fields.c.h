#include "libobs/build/libobs.pch.h"

/* Thin live field and call adapters for the Rust obs_register_output_s()
 * port (#6339): the caller's struct obs_output_info layout (each callback
 * read only when it lies wholly within the caller's size, as HAS_VAL() reads
 * it), find_output(), obs->output_types, the registered protocol list
 * obs->data.protocols, loadingModule->outputs, and the caller's
 * free_type_data stay in C. Rust owns the order, the rules it applies, the
 * split of the protocols and every log message. */

extern obs_module_t *loadingModule;

#define REGISTER_OUTPUT_FIELD_WHOLE(field) \
	obs_module_register_copy_within(offsetof(struct obs_output_info, field), sizeof(info->field), size)
#define REGISTER_OUTPUT_HAS(field) (REGISTER_OUTPUT_FIELD_WHOLE(field) && info->field)

static size_t register_output_fields_copy_size(size_t size)
{
	const size_t u32_fields[] = {offsetof(struct obs_output_info, flags)};
	return obs_module_register_copy_whole_size(size, sizeof(void *), u32_fields,
						   sizeof(u32_fields) / sizeof(u32_fields[0]));
}

const char *obs_module_register_output_fields_id(const struct obs_output_info *info);
const char *obs_module_register_output_fields_id(const struct obs_output_info *info)
{
	return info->id;
}

bool obs_module_register_output_fields_exists(const struct obs_output_info *info);
bool obs_module_register_output_fields_exists(const struct obs_output_info *info)
{
	return find_output(info->id) != NULL;
}

/* The OBS_MODULE_TYPE_RULES_HAS_* bits of the output's callbacks. */
uint32_t obs_module_register_output_fields_callbacks(const struct obs_output_info *info, size_t size);
uint32_t obs_module_register_output_fields_callbacks(const struct obs_output_info *info, size_t size)
{
	uint32_t callbacks = 0;

	if (REGISTER_OUTPUT_HAS(get_name))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_GET_NAME;
	if (REGISTER_OUTPUT_HAS(create))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_CREATE;
	if (REGISTER_OUTPUT_HAS(destroy))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_DESTROY;
	if (REGISTER_OUTPUT_HAS(start))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_START;
	if (REGISTER_OUTPUT_HAS(stop))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_STOP;
	if (REGISTER_OUTPUT_HAS(protocols))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_PROTOCOLS;
	if (REGISTER_OUTPUT_HAS(encoded_packet))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_ENCODED_PACKET;
	if (REGISTER_OUTPUT_HAS(raw_video))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_RAW_VIDEO;
	if (REGISTER_OUTPUT_HAS(raw_audio))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_RAW_AUDIO;
	if (REGISTER_OUTPUT_HAS(raw_audio2))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_RAW_AUDIO2;
	if (REGISTER_OUTPUT_HAS(raw_audio_monitoring))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_RAW_AUDIO_MONITORING;
	return callbacks;
}

/* The caller's flags, read as the C reads them (whatever the size). */
uint32_t obs_module_register_output_fields_flags(const struct obs_output_info *info);
uint32_t obs_module_register_output_fields_flags(const struct obs_output_info *info)
{
	return info->flags;
}

size_t obs_module_register_output_fields_info_size(void);
size_t obs_module_register_output_fields_info_size(void)
{
	return sizeof(struct obs_output_info);
}

/* Copy the whole fields within the size onto a zeroed structure and append
 * it to obs->output_types. */
void obs_module_register_output_fields_push(const struct obs_output_info *info, size_t size);
void obs_module_register_output_fields_push(const struct obs_output_info *info, size_t size)
{
	struct obs_output_info data = {0};

	memcpy(&data, info, register_output_fields_copy_size(size));
	da_push_back(obs->output_types, &data);
}

/* The caller's protocols, read only for a service output, whose rules
 * require them whole within the size and set. */
const char *obs_module_register_output_fields_protocols(const struct obs_output_info *info);
const char *obs_module_register_output_fields_protocols(const struct obs_output_info *info)
{
	return info->protocols;
}

bool obs_module_register_output_fields_protocol_listed(const char *protocol);
bool obs_module_register_output_fields_protocol_listed(const char *protocol)
{
	return obs_module_type_rules_protocol_listed(protocol, obs->data.protocols.array, obs->data.protocols.num);
}

void obs_module_register_output_fields_add_protocol(const char *protocol);
void obs_module_register_output_fields_add_protocol(const char *protocol)
{
	char *new_prtcl = bstrdup(protocol);
	da_push_back(obs->data.protocols, &new_prtcl);
}

bool obs_module_register_output_fields_loading(void);
bool obs_module_register_output_fields_loading(void)
{
	return loadingModule != NULL;
}

void obs_module_register_output_fields_record(const struct obs_output_info *info);
void obs_module_register_output_fields_record(const struct obs_output_info *info)
{
	char *output_id = bstrdup(info->id);
	da_push_back(loadingModule->outputs, &output_id);
}

/* Free the caller's type data only when type_data and free_type_data each
 * lie wholly within the size: a size that ends inside a pointer would leave
 * it partly copied. */
void obs_module_register_output_fields_free_type_data(const struct obs_output_info *info, size_t size);
void obs_module_register_output_fields_free_type_data(const struct obs_output_info *info, size_t size)
{
	if (REGISTER_OUTPUT_FIELD_WHOLE(type_data) && REGISTER_OUTPUT_FIELD_WHOLE(free_type_data) && info->type_data &&
	    info->free_type_data)
		info->free_type_data(info->type_data);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef REGISTER_OUTPUT_HAS
#undef REGISTER_OUTPUT_FIELD_WHOLE
