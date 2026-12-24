#include "frontend/build/frontend-utility-source-create-undo.pch.hpp"

std::string SourceCreateRedoData(obs_source_t *source, obs_sceneitem_t *item, bool visible)
{
	/* The save data has the UUID, so the next Undo finds what Redo restores. */
	OBSDataAutoRelease wrapper = obs_save_source(source);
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
	OBSSourceAutoRelease source = obs_load_source(dat);
	return OBSSource(source.Get());
}
