#include "frontend/build/frontend-components.pch.hpp"

SourceToolbar::SourceToolbar(QWidget *parent, OBSSource source) : QWidget(parent), weakSource(OBSGetWeakRef(source)) {}

SourceToolbar::~SourceToolbar()
{
	propGuard.Invalidate();
}

obs_properties_t *SourceToolbar::EnsureProperties(obs_source_t *source)
{
	if (props && propGuard.IsLoaded()) {
		return props;
	}
	if (!source) {
		return nullptr;
	}

	const SourceToolbarLazy::PropertyLoadToken token = propGuard.BeginRequest();
	OBSProperties loaded(obs_source_properties(source));
	if (!CommitLoadedProperties(token, std::move(loaded))) {
		return nullptr;
	}
	return props;
}

void SourceToolbar::InvalidateProperties()
{
	propGuard.Invalidate();
	props = nullptr;
}

bool SourceToolbar::CommitLoadedProperties(const SourceToolbarLazy::PropertyLoadToken &token, OBSProperties loadedProps)
{
	if (!propGuard.AcceptResult(token)) {
		return false;
	}
	OBSSource current = GetSource();
	if (!current) {
		propGuard.Invalidate();
		props = nullptr;
		return false;
	}
	props = std::move(loadedProps);
	return true;
}

void SourceToolbar::SaveOldProperties(obs_source_t *source)
{
	oldData = obs_data_create();

	OBSDataAutoRelease oldSettings = obs_source_get_settings(source);
	obs_data_apply(oldData, oldSettings);
	obs_data_set_string(oldData, "undo_suuid", obs_source_get_uuid(source));
}

void SourceToolbar::SetUndoProperties(obs_source_t *source, bool repeatable)
{
	if (!oldData) {
		blog(LOG_ERROR, "%s: somehow oldData was null.", __FUNCTION__);
		return;
	}

	OBSBasic *main = OBSBasic::Get();

	OBSSource currentSceneSource = main->GetCurrentSceneSource();
	if (!currentSceneSource) {
		return;
	}
	std::string scene_uuid = obs_source_get_uuid(currentSceneSource);
	auto undo_redo = [scene_uuid = std::move(scene_uuid), main](const std::string &settingsJson) {
		OBSDataAutoRelease settings = obs_data_create_from_json(settingsJson.c_str());
		OBSSourceAutoRelease source = obs_get_source_by_uuid(obs_data_get_string(settings, "undo_suuid"));
		obs_source_reset_settings(source, settings);

		OBSSourceAutoRelease scene_source = obs_get_source_by_uuid(scene_uuid.c_str());
		main->SetCurrentScene(scene_source.Get(), true);

		main->UpdateContextBarDeferred(true);
	};

	OBSDataAutoRelease new_settings = obs_data_create();
	OBSDataAutoRelease curr_settings = obs_source_get_settings(source);
	obs_data_apply(new_settings, curr_settings);
	obs_data_set_string(new_settings, "undo_suuid", obs_source_get_uuid(source));

	std::string undo_data(obs_data_get_json(oldData));
	std::string redo_data(obs_data_get_json(new_settings));

	if (undo_data.compare(redo_data) != 0) {
		main->undo_s.add_action(QTStr("Undo.Properties").arg(obs_source_get_name(source)), undo_redo, undo_redo,
					undo_data, redo_data, repeatable);
	}

	oldData = nullptr;
}
