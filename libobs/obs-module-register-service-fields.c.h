#include "libobs/build/libobs.pch.h"

/* Thin live field and call adapters for the Rust obs_register_service_s()
 * port (#6335): the caller's struct obs_service_info layout (each field read
 * only when it lies wholly within the caller's size, as HAS_VAL() reads it),
 * find_service(), obs->service_types, loadingModule->services, and the
 * caller's free_type_data stay in C. Rust owns the order, the rules it
 * applies and every log message. */

extern obs_module_t *loadingModule;

#define REGISTER_SERVICE_FIELD_WHOLE(field) \
	obs_module_register_copy_within(offsetof(struct obs_service_info, field), sizeof(info->field), size)
#define REGISTER_SERVICE_HAS(field) (REGISTER_SERVICE_FIELD_WHOLE(field) && info->field)

const char *obs_module_register_service_fields_id(const struct obs_service_info *info);
const char *obs_module_register_service_fields_id(const struct obs_service_info *info)
{
	return info->id;
}

bool obs_module_register_service_fields_exists(const struct obs_service_info *info);
bool obs_module_register_service_fields_exists(const struct obs_service_info *info)
{
	return find_service(info->id) != NULL;
}

/* The OBS_MODULE_TYPE_RULES_HAS_* bits of the service's callbacks. */
uint32_t obs_module_register_service_fields_callbacks(const struct obs_service_info *info, size_t size);
uint32_t obs_module_register_service_fields_callbacks(const struct obs_service_info *info, size_t size)
{
	uint32_t callbacks = 0;

	if (REGISTER_SERVICE_HAS(get_name))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_GET_NAME;
	if (REGISTER_SERVICE_HAS(create))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_CREATE;
	if (REGISTER_SERVICE_HAS(destroy))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_DESTROY;
	if (REGISTER_SERVICE_HAS(get_protocol))
		callbacks |= OBS_MODULE_TYPE_RULES_HAS_GET_PROTOCOL;
	return callbacks;
}

size_t obs_module_register_service_fields_info_size(void);
size_t obs_module_register_service_fields_info_size(void)
{
	return sizeof(struct obs_service_info);
}

/* Copy the whole pointer fields within the size onto a zeroed structure and
 * append it to obs->service_types (the structure has no 32-bit fields). */
void obs_module_register_service_fields_push(const struct obs_service_info *info, size_t size);
void obs_module_register_service_fields_push(const struct obs_service_info *info, size_t size)
{
	struct obs_service_info data = {0};

	memcpy(&data, info, obs_module_register_copy_whole_size(size, sizeof(void *), NULL, 0));
	da_push_back(obs->service_types, &data);
}

bool obs_module_register_service_fields_loading(void);
bool obs_module_register_service_fields_loading(void)
{
	return loadingModule != NULL;
}

void obs_module_register_service_fields_record(const struct obs_service_info *info);
void obs_module_register_service_fields_record(const struct obs_service_info *info)
{
	char *service_id = bstrdup(info->id);
	da_push_back(loadingModule->services, &service_id);
}

/* Free the caller's type data only when type_data and free_type_data each
 * lie wholly within the size: a size that ends inside a pointer would leave
 * it partly copied. */
void obs_module_register_service_fields_free_type_data(const struct obs_service_info *info, size_t size);
void obs_module_register_service_fields_free_type_data(const struct obs_service_info *info, size_t size)
{
	if (REGISTER_SERVICE_FIELD_WHOLE(type_data) && REGISTER_SERVICE_FIELD_WHOLE(free_type_data) &&
	    info->type_data && info->free_type_data)
		info->free_type_data(info->type_data);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef REGISTER_SERVICE_HAS
#undef REGISTER_SERVICE_FIELD_WHOLE
