#include "frontend/build/frontend-components.pch.hpp"

static QString game_capture_mode_label(obs_module_t *mod, const std::string &mode)
{
	if (!mod) {
		return QString::fromStdString(mode);
	}
	const char *key = nullptr;
	if (mode == "any_fullscreen") {
		key = "GameCapture.AnyFullscreen";
	} else if (mode == "window") {
		key = "GameCapture.CaptureWindow";
	} else if (mode == "hotkey") {
		key = "GameCapture.UseHotkey";
	}
	if (!key) {
		return QString::fromStdString(mode);
	}
	const char *text = obs_module_get_locale_text(mod, key);
	return text ? QString::fromUtf8(text) : QString::fromStdString(mode);
}

GameCaptureToolbar::GameCaptureToolbar(QWidget *parent, OBSSource source)
	: SourceToolbar(parent, source),
	  ui(new Ui_GameCaptureToolbar)
{
	ui->setupUi(this);

	obs_module_t *mod = obs_get_module("win-capture");
	if (!mod) {
		return;
	}

	ui->modeLabel->setText(obs_module_get_locale_text(mod, "Mode"));
	ui->windowLabel->setText(obs_module_get_locale_text(mod, "WindowCapture.Window"));

	OBSDataAutoRelease settings = obs_source_get_settings(source);
	const char *modeVal = obs_data_get_string(settings, "capture_mode");
	const char *windowVal = obs_data_get_string(settings, "window");
	std::string cur_mode = modeVal ? modeVal : "";
	std::string cur_window = windowVal ? windowVal : "";

	SourceToolbarLazy::SeedLazyComboBox(ui->mode, cur_mode, game_capture_mode_label(mod, cur_mode));
	SourceToolbarLazy::SeedLazyComboBox(ui->window, cur_window);

	new SourceToolbarLazy::LazyComboPopupFilter(ui->mode, [this]() { PopulatePropertiesOnDemand(); });
	new SourceToolbarLazy::LazyComboPopupFilter(ui->window, [this]() { PopulatePropertiesOnDemand(); });

	UpdateWindowVisibility();
}

GameCaptureToolbar::~GameCaptureToolbar() {}

void GameCaptureToolbar::PopulatePropertiesOnDemand()
{
	if (propertiesPopulated) {
		return;
	}

	OBSSource source = GetSource();
	if (!source) {
		return;
	}

	obs_properties_t *loaded = EnsureProperties(source);
	if (!loaded) {
		return;
	}

	OBSDataAutoRelease settings = obs_source_get_settings(source);
	const char *modeVal = obs_data_get_string(settings, "capture_mode");
	const char *windowVal = obs_data_get_string(settings, "window");
	std::string cur_mode = modeVal ? modeVal : "";
	std::string cur_window = windowVal ? windowVal : "";

	ui->mode->blockSignals(true);
	ui->mode->clear();
	obs_property_t *p = obs_properties_get(loaded, "capture_mode");
	int cur_idx = FillPropertyCombo(ui->mode, p, cur_mode);
	ui->mode->setCurrentIndex(cur_idx);
	ui->mode->blockSignals(false);

	ui->window->blockSignals(true);
	ui->window->clear();
	p = obs_properties_get(loaded, "window");
	cur_idx = FillPropertyCombo(ui->window, p, cur_window);
	ui->window->setCurrentIndex(cur_idx);
	ui->window->blockSignals(false);

	if (cur_idx != -1 && p && obs_property_list_item_disabled(p, static_cast<size_t>(cur_idx))) {
		SetComboItemEnabled(ui->window, cur_idx, false);
	}

	UpdateWindowVisibility();
	propertiesPopulated = true;
}

void GameCaptureToolbar::UpdateWindowVisibility()
{
	QString mode = ui->mode->currentData().toString();
	bool is_window = (mode == "window");
	ui->windowLabel->setVisible(is_window);
	ui->window->setVisible(is_window);
}

void GameCaptureToolbar::on_mode_currentIndexChanged(int idx)
{
	OBSSource source = GetSource();
	if (idx == -1 || !source) {
		return;
	}

	QString id = ui->mode->itemData(idx).toString();

	SaveOldProperties(source);
	OBSDataAutoRelease settings = obs_data_create();
	obs_data_set_string(settings, "capture_mode", QT_TO_UTF8(id));
	obs_source_update(source, settings);
	SetUndoProperties(source);

	UpdateWindowVisibility();
}

void GameCaptureToolbar::on_window_currentIndexChanged(int idx)
{
	OBSSource source = GetSource();
	if (idx == -1 || !source) {
		return;
	}

	QString id = ui->window->itemData(idx).toString();

	SaveOldProperties(source);
	OBSDataAutoRelease settings = obs_data_create();
	obs_data_set_string(settings, "window", QT_TO_UTF8(id));
	obs_source_update(source, settings);
	SetUndoProperties(source);
}
