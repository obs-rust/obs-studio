#include "libobs/build/libobs.pch.h"

extern obs_module_t *loadingModule;

/* A registration copies only the fields of the caller's structure that lie
 * wholly within its size, the rule HAS_VAL() applies to the callbacks. A
 * field the size ends inside stays zero instead of keeping some of the
 * caller's bytes: a partly copied pointer would be called later, an
 * optional callback when OBS needs it and free_type_data at shutdown.
 *
 * Every field of the four info structures is a pointer, aligned to and as
 * large as a pointer, except the 32-bit fields each type lists here, and
 * obs_module_register_copy_whole_size() (obs-module-register-copy.c) ends the
 * copy at the last whole one. */
static size_t whole_fields_size(size_t size, const size_t *u32_fields, size_t count)
{
	return obs_module_register_copy_whole_size(size, sizeof(void *), u32_fields, count);
}

/* The 32-bit fields. */
_Static_assert(sizeof(((struct obs_source_info *)NULL)->type) == sizeof(uint32_t), "obs_source_info.type");
_Static_assert(sizeof(((struct obs_source_info *)NULL)->output_flags) == sizeof(uint32_t),
	       "obs_source_info.output_flags");
_Static_assert(sizeof(((struct obs_source_info *)NULL)->icon_type) == sizeof(uint32_t), "obs_source_info.icon_type");
_Static_assert(sizeof(((struct obs_source_info *)NULL)->version) == sizeof(uint32_t), "obs_source_info.version");

/* The constant obs-module-register-copy.h copies. */
_Static_assert(OBS_MODULE_REGISTER_COPY_SOURCE_TYPE_TRANSITION == OBS_SOURCE_TYPE_TRANSITION,
	       "OBS_SOURCE_TYPE_TRANSITION");

static size_t copy_size_obs_source_info(size_t size)
{
	const size_t u32_fields[] = {
		offsetof(struct obs_source_info, type),
		offsetof(struct obs_source_info, output_flags),
		offsetof(struct obs_source_info, icon_type),
		offsetof(struct obs_source_info, version),
	};
	return whole_fields_size(size, u32_fields, sizeof(u32_fields) / sizeof(u32_fields[0]));
}

#define REGISTER_OBS_DEF(size_var, structure, dest, info)                                               \
	do {                                                                                            \
		struct structure data = {0};                                                            \
		switch (obs_module_register_copy_gate(size_var, sizeof(data))) {                        \
		case OBS_MODULE_REGISTER_COPY_OUTSIDE_LOAD:                                             \
			blog(LOG_ERROR, "Tried to register " #structure " outside of obs_module_load"); \
			return;                                                                         \
		case OBS_MODULE_REGISTER_COPY_TOO_LARGE:                                                \
			blog(LOG_ERROR,                                                                 \
			     "Tried to register " #structure " with size %llu which is more "           \
			     "than libobs currently supports "                                          \
			     "(%llu)",                                                                  \
			     (long long unsigned)size_var, (long long unsigned)sizeof(data));           \
			goto error;                                                                     \
		case OBS_MODULE_REGISTER_COPY_COPY:                                                     \
		default:                                                                                \
			break;                                                                          \
		}                                                                                       \
                                                                                                        \
		memcpy(&data, info, copy_size_##structure(size_var));                                   \
		da_push_back(dest, &data);                                                              \
	} while (false)

#define HAS_VAL(type, info, val) \
	(obs_module_register_copy_within(offsetof(type, val), sizeof(info->val), size) && info->val)

#define HANDLE_ERROR(size_var, structure, info)                                         \
	do {                                                                            \
		/* Free the caller's type data only when type_data and          \
		 * free_type_data each lie wholly within the size, as in        \
		 * HAS_VAL(): a size that ends inside a pointer would leave it  \
		 * partly copied, and calling that jumps to a wrong address.    \
		 */                                                             \
		if (obs_module_register_copy_within(offsetof(struct structure, type_data),             \
						    sizeof(info->type_data), (size_var)) &&            \
		    obs_module_register_copy_within(offsetof(struct structure, free_type_data),        \
						    sizeof(info->free_type_data), (size_var)) &&       \
		    info->type_data && info->free_type_data)                                           \
			info->free_type_data(info->type_data);                                     \
	} while (false)

#define source_warn(format, ...) blog(LOG_WARNING, "obs_register_source: " format, ##__VA_ARGS__)

void obs_register_source_s(const struct obs_source_info *info, size_t size)
{
	struct obs_source_info data = {0};
	obs_source_info_array_t *array = NULL;
	enum obs_module_source_rules_error err;
	uint32_t callbacks = 0;

	switch (obs_module_source_rules_list_of(info->type)) {
	case OBS_MODULE_SOURCE_RULES_LIST_INPUT:
		array = &obs->input_types;
		break;
	case OBS_MODULE_SOURCE_RULES_LIST_FILTER:
		array = &obs->filter_types;
		break;
	case OBS_MODULE_SOURCE_RULES_LIST_TRANSITION:
		array = &obs->transition_types;
		break;
	case OBS_MODULE_SOURCE_RULES_LIST_NONE:
		break;
	case OBS_MODULE_SOURCE_RULES_LIST_UNKNOWN:
	default:
		source_warn("Tried to register unknown source type: %u", info->type);
		goto error;
	}

	/* The duplicate is looked up with the version the copy registers:
	 * the caller's only when it lies wholly within the size, 0 otherwise.
	 * A plugin built against an older header passes a size that ends
	 * before it. */
	if (get_source_info2(info->id, HAS_VAL(struct obs_source_info, info, version) ? info->version : 0)) {
		source_warn("Source '%s' already exists!  "
			    "Duplicate library?",
			    info->id);
		goto error;
	}

	if (!obs_module_source_rules_size_supported(size, sizeof(data))) {
		source_warn("Tried to register obs_source_info with size "
			    "%llu which is more than libobs currently "
			    "supports (%llu)",
			    (long long unsigned)size, (long long unsigned)sizeof(data));
		goto error;
	}

	memcpy(&data, info, copy_size_obs_source_info(size));

	if (obs_module_register_copy_ignores_size((uint32_t)data.type)) {
		if (data.get_width)
			source_warn("get_width ignored registering "
				    "transition '%s'",
				    data.id);
		if (data.get_height)
			source_warn("get_height ignored registering "
				    "transition '%s'",
				    data.id);
	}

	data.output_flags = obs_module_source_rules_output_flags(data.type, data.output_flags);

	if (HAS_VAL(struct obs_source_info, info, get_name))
		callbacks |= OBS_MODULE_SOURCE_RULES_HAS_GET_NAME;
	if (HAS_VAL(struct obs_source_info, info, get_width))
		callbacks |= OBS_MODULE_SOURCE_RULES_HAS_GET_WIDTH;
	if (HAS_VAL(struct obs_source_info, info, get_height))
		callbacks |= OBS_MODULE_SOURCE_RULES_HAS_GET_HEIGHT;
	if (HAS_VAL(struct obs_source_info, info, audio_render))
		callbacks |= OBS_MODULE_SOURCE_RULES_HAS_AUDIO_RENDER;

	/* The required callbacks are checked against the caller's type and
	 * flags, the composite rules against the normalized flags. */
#define source_required(val)                                                                 \
	blog(LOG_ERROR,                                                                       \
	     "Required value '" #val "' for "                                                 \
	     "'%s' not found.  obs_register_source failed.",                                  \
	     info->id)
	err = obs_module_source_rules_check(info->type, info->output_flags, data.output_flags, callbacks);
	switch (err) {
	case OBS_MODULE_SOURCE_RULES_OK:
		break;
	case OBS_MODULE_SOURCE_RULES_COMPOSITE_AUDIO:
		source_warn("Source '%s': Composite sources "
			    "cannot be audio sources",
			    info->id);
		break;
	case OBS_MODULE_SOURCE_RULES_COMPOSITE_ASYNC:
		source_warn("Source '%s': Composite sources "
			    "cannot be async sources",
			    info->id);
		break;
	case OBS_MODULE_SOURCE_RULES_NO_GET_NAME:
		source_required(get_name);
		break;
	case OBS_MODULE_SOURCE_RULES_NO_GET_WIDTH:
		source_required(get_width);
		break;
	case OBS_MODULE_SOURCE_RULES_NO_GET_HEIGHT:
		source_required(get_height);
		break;
	case OBS_MODULE_SOURCE_RULES_NO_AUDIO_RENDER:
		source_required(audio_render);
		break;
	}
	if (err != OBS_MODULE_SOURCE_RULES_OK)
		goto error;
#undef source_required

	/* version-related stuff */
	data.unversioned_id = data.id;
	data.id = obs_module_source_rules_versioned_id(data.id, data.version);

	if (array)
		da_push_back(*array, &data);
	da_push_back(obs->source_types, &data);

	/* The loading module names the type only once it is registered. */
	if (loadingModule) {
		char *source_id = bstrdup(info->id);
		da_push_back(loadingModule->sources, &source_id);
	}
	return;

error:
	HANDLE_ERROR(size, obs_source_info, info);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef REGISTER_OBS_DEF
#undef HAS_VAL
#undef HANDLE_ERROR
#undef source_warn
