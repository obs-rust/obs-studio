#include "libobs/build/libobs.pch.h"

/* Thin live field and call adapters for the Rust obs_register_source_s()
 * port (#6343): the caller's struct obs_source_info layout (each callback
 * read only when it lies wholly within the caller's size, as HAS_VAL() reads
 * it; type and output_flags whatever the size, as the C reads them), the
 * copy of its whole fields, get_source_info2(), obs->input_types,
 * obs->filter_types, obs->transition_types, obs->source_types,
 * loadingModule->sources, and the caller's free_type_data stay in C. Rust
 * owns the order, the rules it applies, the versioned id and every log
 * message. */

extern obs_module_t *loadingModule;

#define REGISTER_SOURCE_FIELD_WHOLE(field) \
	obs_module_register_copy_within(offsetof(struct obs_source_info, field), sizeof(info->field), size)
#define REGISTER_SOURCE_HAS(field) (REGISTER_SOURCE_FIELD_WHOLE(field) && info->field)

/* The copy obs_register_source_s() makes once the size is supported: the
 * whole fields within the size on a zeroed structure. */
static void register_source_fields_copy(const struct obs_source_info *info, size_t size, struct obs_source_info *data)
{
	const size_t u32_fields[] = {
		offsetof(struct obs_source_info, type),
		offsetof(struct obs_source_info, output_flags),
		offsetof(struct obs_source_info, icon_type),
		offsetof(struct obs_source_info, version),
	};

	memset(data, 0, sizeof(*data));
	memcpy(data, info,
	       obs_module_register_copy_whole_size(size, sizeof(void *), u32_fields,
						   sizeof(u32_fields) / sizeof(u32_fields[0])));
}

const char *obs_module_register_source_fields_id(const struct obs_source_info *info);
const char *obs_module_register_source_fields_id(const struct obs_source_info *info)
{
	return info->id;
}

uint32_t obs_module_register_source_fields_type(const struct obs_source_info *info);
uint32_t obs_module_register_source_fields_type(const struct obs_source_info *info)
{
	return (uint32_t)info->type;
}

uint32_t obs_module_register_source_fields_flags(const struct obs_source_info *info);
uint32_t obs_module_register_source_fields_flags(const struct obs_source_info *info)
{
	return info->output_flags;
}

/* The version the duplicate lookup uses: the caller's only when it lies
 * wholly within the size. */
uint32_t obs_module_register_source_fields_version(const struct obs_source_info *info, size_t size);
uint32_t obs_module_register_source_fields_version(const struct obs_source_info *info, size_t size)
{
	return REGISTER_SOURCE_HAS(version) ? info->version : 0;
}

bool obs_module_register_source_fields_exists(const struct obs_source_info *info, uint32_t version);
bool obs_module_register_source_fields_exists(const struct obs_source_info *info, uint32_t version)
{
	return get_source_info2(info->id, version) != NULL;
}

size_t obs_module_register_source_fields_info_size(void);
size_t obs_module_register_source_fields_info_size(void)
{
	return sizeof(struct obs_source_info);
}

/* The copy's fields, read only once the size is supported. */
uint32_t obs_module_register_source_fields_copied_type(const struct obs_source_info *info, size_t size);
uint32_t obs_module_register_source_fields_copied_type(const struct obs_source_info *info, size_t size)
{
	struct obs_source_info data;

	register_source_fields_copy(info, size, &data);
	return (uint32_t)data.type;
}

uint32_t obs_module_register_source_fields_copied_flags(const struct obs_source_info *info, size_t size);
uint32_t obs_module_register_source_fields_copied_flags(const struct obs_source_info *info, size_t size)
{
	struct obs_source_info data;

	register_source_fields_copy(info, size, &data);
	return data.output_flags;
}

bool obs_module_register_source_fields_copied_get_width(const struct obs_source_info *info, size_t size);
bool obs_module_register_source_fields_copied_get_width(const struct obs_source_info *info, size_t size)
{
	struct obs_source_info data;

	register_source_fields_copy(info, size, &data);
	return data.get_width != NULL;
}

bool obs_module_register_source_fields_copied_get_height(const struct obs_source_info *info, size_t size);
bool obs_module_register_source_fields_copied_get_height(const struct obs_source_info *info, size_t size)
{
	struct obs_source_info data;

	register_source_fields_copy(info, size, &data);
	return data.get_height != NULL;
}

uint32_t obs_module_register_source_fields_copied_version(const struct obs_source_info *info, size_t size);
uint32_t obs_module_register_source_fields_copied_version(const struct obs_source_info *info, size_t size)
{
	struct obs_source_info data;

	register_source_fields_copy(info, size, &data);
	return data.version;
}

const char *obs_module_register_source_fields_copied_id(const struct obs_source_info *info, size_t size);
const char *obs_module_register_source_fields_copied_id(const struct obs_source_info *info, size_t size)
{
	struct obs_source_info data;

	register_source_fields_copy(info, size, &data);
	return data.id;
}

/* The OBS_MODULE_SOURCE_RULES_HAS_* bits of the source's callbacks. */
uint32_t obs_module_register_source_fields_callbacks(const struct obs_source_info *info, size_t size);
uint32_t obs_module_register_source_fields_callbacks(const struct obs_source_info *info, size_t size)
{
	uint32_t callbacks = 0;

	if (REGISTER_SOURCE_HAS(get_name))
		callbacks |= OBS_MODULE_SOURCE_RULES_HAS_GET_NAME;
	if (REGISTER_SOURCE_HAS(get_width))
		callbacks |= OBS_MODULE_SOURCE_RULES_HAS_GET_WIDTH;
	if (REGISTER_SOURCE_HAS(get_height))
		callbacks |= OBS_MODULE_SOURCE_RULES_HAS_GET_HEIGHT;
	if (REGISTER_SOURCE_HAS(audio_render))
		callbacks |= OBS_MODULE_SOURCE_RULES_HAS_AUDIO_RENDER;
	return callbacks;
}

/* Copy the whole fields within the size onto a zeroed structure, set its
 * normalized flags, its unversioned id (the copy's id) and its id (a copy of
 * the versioned id Rust made, or NULL), and append it to the type's list
 * (an OBS_MODULE_SOURCE_RULES_LIST_* value), then to obs->source_types. */
void obs_module_register_source_fields_push(const struct obs_source_info *info, size_t size, uint32_t list,
					    uint32_t flags, const char *id);
void obs_module_register_source_fields_push(const struct obs_source_info *info, size_t size, uint32_t list,
					    uint32_t flags, const char *id)
{
	struct obs_source_info data;

	register_source_fields_copy(info, size, &data);
	data.output_flags = flags;
	data.unversioned_id = data.id;
	data.id = id ? bstrdup_n(id, strlen(id)) : NULL;

	switch (list) {
	case OBS_MODULE_SOURCE_RULES_LIST_INPUT:
		da_push_back(obs->input_types, &data);
		break;
	case OBS_MODULE_SOURCE_RULES_LIST_FILTER:
		da_push_back(obs->filter_types, &data);
		break;
	case OBS_MODULE_SOURCE_RULES_LIST_TRANSITION:
		da_push_back(obs->transition_types, &data);
		break;
	default:
		break;
	}
	da_push_back(obs->source_types, &data);
}

bool obs_module_register_source_fields_loading(void);
bool obs_module_register_source_fields_loading(void)
{
	return loadingModule != NULL;
}

void obs_module_register_source_fields_record(const struct obs_source_info *info);
void obs_module_register_source_fields_record(const struct obs_source_info *info)
{
	char *source_id = bstrdup(info->id);
	da_push_back(loadingModule->sources, &source_id);
}

/* Free the caller's type data only when type_data and free_type_data each
 * lie wholly within the size: a size that ends inside a pointer would leave
 * it partly copied. */
void obs_module_register_source_fields_free_type_data(const struct obs_source_info *info, size_t size);
void obs_module_register_source_fields_free_type_data(const struct obs_source_info *info, size_t size)
{
	if (REGISTER_SOURCE_FIELD_WHOLE(type_data) && REGISTER_SOURCE_FIELD_WHOLE(free_type_data) && info->type_data &&
	    info->free_type_data)
		info->free_type_data(info->type_data);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef REGISTER_SOURCE_HAS
#undef REGISTER_SOURCE_FIELD_WHOLE
