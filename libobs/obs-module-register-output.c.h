#include "libobs/build/libobs.pch.h"

extern obs_module_t *loadingModule;

_Static_assert(sizeof(((struct obs_output_info *)NULL)->flags) == sizeof(uint32_t), "obs_output_info.flags");

static size_t copy_size_obs_output_info(size_t size)
{
	const size_t u32_fields[] = {offsetof(struct obs_output_info, flags)};
	return obs_module_register_copy_whole_size(size, sizeof(void *), u32_fields,
						   sizeof(u32_fields) / sizeof(u32_fields[0]));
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

/* The message of a missing callback, as CHECK_REQUIRED_VAL logged it. */
#define type_required(val, func)                             \
	blog(LOG_ERROR,                                      \
	     "Required value '" #val "' for "                \
	     "'%s' not found.  " #func " failed.",           \
	     info->id)
#define has_val(type, val, bit)                   \
	do {                                      \
		if (HAS_VAL(type, info, val))     \
			callbacks |= OBS_MODULE_TYPE_RULES_HAS_##bit; \
	} while (false)

#define output_warn(format, ...) blog(LOG_WARNING, "obs_register_output: " format, __VA_ARGS__)

void obs_register_output_s(const struct obs_output_info *info, size_t size)
{
	enum obs_module_type_rules_error err;
	uint32_t callbacks = 0;

	if (find_output(info->id)) {
		output_warn("Output id '%s' already exists!  "
			    "Duplicate library?",
			    info->id);
		goto error;
	}

	has_val(struct obs_output_info, get_name, GET_NAME);
	has_val(struct obs_output_info, create, CREATE);
	has_val(struct obs_output_info, destroy, DESTROY);
	has_val(struct obs_output_info, start, START);
	has_val(struct obs_output_info, stop, STOP);
	has_val(struct obs_output_info, protocols, PROTOCOLS);
	has_val(struct obs_output_info, encoded_packet, ENCODED_PACKET);
	has_val(struct obs_output_info, raw_video, RAW_VIDEO);
	has_val(struct obs_output_info, raw_audio, RAW_AUDIO);
	has_val(struct obs_output_info, raw_audio2, RAW_AUDIO2);
	has_val(struct obs_output_info, raw_audio_monitoring, RAW_AUDIO_MONITORING);

	err = obs_module_type_rules_output_check(info->flags, callbacks);
	switch (err) {
	case OBS_MODULE_TYPE_RULES_OK:
		break;
	case OBS_MODULE_TYPE_RULES_NO_GET_NAME:
		type_required(get_name, obs_register_output);
		break;
	case OBS_MODULE_TYPE_RULES_NO_CREATE:
		type_required(create, obs_register_output);
		break;
	case OBS_MODULE_TYPE_RULES_NO_DESTROY:
		type_required(destroy, obs_register_output);
		break;
	case OBS_MODULE_TYPE_RULES_NO_START:
		type_required(start, obs_register_output);
		break;
	case OBS_MODULE_TYPE_RULES_NO_STOP:
		type_required(stop, obs_register_output);
		break;
	case OBS_MODULE_TYPE_RULES_NO_PROTOCOLS:
		type_required(protocols, obs_register_output);
		break;
	case OBS_MODULE_TYPE_RULES_NO_ENCODED_PACKET:
		type_required(encoded_packet, obs_register_output);
		break;
	case OBS_MODULE_TYPE_RULES_NO_RAW_VIDEO:
		type_required(raw_video, obs_register_output);
		break;
	case OBS_MODULE_TYPE_RULES_NO_RAW_AUDIO:
		type_required(raw_audio, obs_register_output);
		break;
	case OBS_MODULE_TYPE_RULES_NO_RAW_AUDIO2:
		type_required(raw_audio2, obs_register_output);
		break;
	default:
		break;
	}
	if (err != OBS_MODULE_TYPE_RULES_OK)
		goto error;

	REGISTER_OBS_DEF(size, obs_output_info, obs->output_types, info);

	if (info->flags & OBS_OUTPUT_SERVICE) {
		char **protocols = strlist_split(info->protocols, ';', false);
		for (char **protocol = protocols; *protocol; ++protocol) {
			if (obs_module_type_rules_protocol_listed(*protocol, obs->data.protocols.array,
								  obs->data.protocols.num))
				continue;
			char *new_prtcl = bstrdup(*protocol);
			da_push_back(obs->data.protocols, &new_prtcl);
		}
		strlist_free(protocols);
	}

	if (loadingModule) {
		char *output_id = bstrdup(info->id);
		da_push_back(loadingModule->outputs, &output_id);
	}

	return;

error:
	HANDLE_ERROR(size, obs_output_info, info);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef type_required
#undef has_val
#undef REGISTER_OBS_DEF
#undef HAS_VAL
#undef HANDLE_ERROR
#undef output_warn
