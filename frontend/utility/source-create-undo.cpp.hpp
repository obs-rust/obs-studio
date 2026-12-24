#include "frontend/build/frontend-utility-source-create-undo.pch.hpp"

std::string SourceCreateRedoData(obs_source_t *source, obs_sceneitem_t *item, bool visible)
{
	OBSDataAutoRelease wrapper = obs_data_create();
	obs_data_set_string(wrapper, "id", obs_source_get_unversioned_id(source));
	obs_data_set_string(wrapper, "name", obs_source_get_name(source));
	obs_data_set_int(wrapper, "item_id", obs_sceneitem_get_id(item));
	obs_data_set_bool(wrapper, "visible", visible);
	return obs_data_get_json(wrapper);
}

void SourceCreateUndo(const std::string &uuid)
{
	OBSSourceAutoRelease source = obs_get_source_by_uuid(uuid.c_str());
	obs_source_remove(source);
}

OBSSource SourceCreateRedo(const std::string &data)
{
	OBSDataAutoRelease dat = obs_data_create_from_json(data.c_str());
	const char *v_id = obs_get_latest_input_type_id(obs_data_get_string(dat, "id"));
	OBSSourceAutoRelease source = obs_source_create(v_id, obs_data_get_string(dat, "name"), nullptr, nullptr);
	return OBSSource(source.Get());
}
