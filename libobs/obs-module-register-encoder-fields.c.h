#include "libobs/build/libobs.pch.h"

/* Thin live field and call adapters for the Rust obs_register_encoder_s()
 * port (#6331): the caller's struct obs_encoder_info layout (each field read
 * only when it lies wholly within the caller's size, as HAS_VAL() reads it),
 * find_encoder(), obs->encoder_types, loadingModule->encoders, and the
 * caller's free_type_data stay in C. Rust owns the order, the rules it
 * applies and every log message. */

extern obs_module_t *loadingModule;

#define REGISTER_ENCODER_FIELD_WHOLE(field) \
	obs_module_register_copy_within(offsetof(struct obs_encoder_info, field), sizeof(info->field), size)
#define REGISTER_ENCODER_HAS(field) (REGISTER_ENCODER_FIELD_WHOLE(field) && info->field)

static size_t register_encoder_fields_copy_size(size_t size)
{
	const size_t u32_fields[] = {
		offsetof(struct obs_encoder_info, type),
		offsetof(struct obs_encoder_info, caps),
	};
	return obs_module_register_copy_whole_size(size, sizeof(void *), u32_fields,
						   sizeof(u32_fields) / sizeof(u32_fields[0]));
}

const char *obs_module_register_encoder_fields_id(const struct obs_encoder_info *info);
const char *obs_module_register_encoder_fields_id(const struct obs_encoder_info *info)
{
	return info->id;
}

bool obs_module_register_encoder_fields_exists(const struct obs_encoder_info *info);
bool obs_module_register_encoder_fields_exists(const struct obs_encoder_info *info)
{
	return find_encoder(info->id) != NULL;
}

/* The OBS_MODULE_TYPE_RULES_HAS_* bits of the encoder's callbacks. */
uint32_t obs_module_register_encoder_fields_callbacks(const struct obs_encoder_info *info, size_t size);
uint32_t obs_module_register_encoder_fields_callbacks(const struct obs_encoder_info *info, size_t size)
{
	uint32_t callbacks = 0;

	if (REGISTER_ENCODER_HAS(get_name))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_GET_NAME;
	if (REGISTER_ENCODER_HAS(create))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_CREATE;
	if (REGISTER_ENCODER_HAS(destroy))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_DESTROY;
	if (REGISTER_ENCODER_HAS(encode))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_ENCODE;
	if (REGISTER_ENCODER_HAS(encode_texture))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_ENCODE_TEXTURE;
	if (REGISTER_ENCODER_HAS(encode_texture2))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_ENCODE_TEXTURE2;
	if (REGISTER_ENCODER_HAS(get_frame_size))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_GET_FRAME_SIZE;
	return callbacks;
}

uint32_t obs_module_register_encoder_fields_type(const struct obs_encoder_info *info);
uint32_t obs_module_register_encoder_fields_type(const struct obs_encoder_info *info)
{
	return (uint32_t)info->type;
}

/* The caller's capabilities when they lie wholly within the size, else 0. */
uint32_t obs_module_register_encoder_fields_caps(const struct obs_encoder_info *info, size_t size);
uint32_t obs_module_register_encoder_fields_caps(const struct obs_encoder_info *info, size_t size)
{
	return REGISTER_ENCODER_HAS(caps) ? info->caps : 0;
}

size_t obs_module_register_encoder_fields_info_size(void);
size_t obs_module_register_encoder_fields_info_size(void)
{
	return sizeof(struct obs_encoder_info);
}

/* Copy the whole fields within the size onto a zeroed structure and append
 * it to obs->encoder_types. */
void obs_module_register_encoder_fields_push(const struct obs_encoder_info *info, size_t size);
void obs_module_register_encoder_fields_push(const struct obs_encoder_info *info, size_t size)
{
	struct obs_encoder_info data = {0};

	memcpy(&data, info, register_encoder_fields_copy_size(size));
	da_push_back(obs->encoder_types, &data);
}

bool obs_module_register_encoder_fields_loading(void);
bool obs_module_register_encoder_fields_loading(void)
{
	return loadingModule != NULL;
}

void obs_module_register_encoder_fields_record(const struct obs_encoder_info *info);
void obs_module_register_encoder_fields_record(const struct obs_encoder_info *info)
{
	char *encoder_id = bstrdup(info->id);
	da_push_back(loadingModule->encoders, &encoder_id);
}

/* Free the caller's type data only when type_data and free_type_data each
 * lie wholly within the size: a size that ends inside a pointer would leave
 * it partly copied. */
void obs_module_register_encoder_fields_free_type_data(const struct obs_encoder_info *info, size_t size);
void obs_module_register_encoder_fields_free_type_data(const struct obs_encoder_info *info, size_t size)
{
	if (REGISTER_ENCODER_FIELD_WHOLE(type_data) && REGISTER_ENCODER_FIELD_WHOLE(free_type_data) &&
	    info->type_data && info->free_type_data)
		info->free_type_data(info->type_data);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef REGISTER_ENCODER_HAS
#undef REGISTER_ENCODER_FIELD_WHOLE
