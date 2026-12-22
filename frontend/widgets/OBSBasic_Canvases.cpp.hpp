/******************************************************************************
    Copyright (C) 2025 by Dennis Sädtler <saedtler@twitch.tv>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "frontend/build/frontend-widgets.pch.hpp"

void OBSBasic::CanvasRemoved(void *data, calldata_t *params)
{
	OBSCanvas canvas = static_cast<obs_canvas_t *>(calldata_ptr(params, "canvas"));
	QMetaObject::invokeMethod(static_cast<OBSBasic *>(data), &OBSBasic::RemoveCanvas, canvas);
}

const OBS::Canvas &OBSBasic::AddCanvas(const std::string &name, obs_video_info *ovi, int flags)
{
	OBSCanvas canvas = obs_canvas_create(name.c_str(), ovi, static_cast<uint32_t>(flags));
	auto &it = canvases.emplace_back(canvas);
	OnEvent(OBS_FRONTEND_EVENT_CANVAS_ADDED);
	return it;
}

bool OBSBasic::RemoveCanvas(OBSCanvas canvas)
{
	bool removed = false;
	if (!canvas) {
		return removed;
	}

	if (OBSCanvas current = GetPortraitCanvas(); current && current == canvas) {
		ClearPortraitCanvasMirror();
		portraitCanvas = nullptr;
	}

	auto canvas_it = std::find(std::begin(canvases), std::end(canvases), canvas);
	if (canvas_it != std::end(canvases)) {
		// Move canvas to a temporary object to delay removal of the canvas and calls to its signal handlers
		// until after erase() completes. This is to avoid issues with recursion coming from the
		// CanvasRemoved() signal handler.
		OBS::Canvas tmp = std::move(*canvas_it);
		canvases.erase(canvas_it);
		removed = true;
	}

	if (removed) {
		OnEvent(OBS_FRONTEND_EVENT_CANVAS_REMOVED);
		UpdatePortraitCanvasDockUI();
	}

	return removed;
}

void OBSBasic::ClearCanvases()
{
	ClearPortraitCanvasMirror();
	portraitCanvas = nullptr;

	// Delete canvases one-by-one to ensure OBS_FRONTEND_EVENT_CANVAS_REMOVED is sent for each
	while (!canvases.empty()) {
		RemoveCanvas(OBSCanvas(canvases.back()));
	}
}

OBSCanvas OBSBasic::GetPortraitCanvas() const
{
	return OBSGetStrongRef(portraitCanvas);
}

void OBSBasic::ClearPortraitCanvasMirror()
{
	if (OBSCanvas canvas = GetPortraitCanvas()) {
		obs_canvas_set_channel(canvas, 0, nullptr);
	}
	if (portraitMirrorItem) {
		obs_sceneitem_remove(portraitMirrorItem);
		portraitMirrorItem = nullptr;
	}
	portraitMirrorScene = nullptr;
}

void OBSBasic::LoadPortraitCanvasConfig()
{
	PortraitCanvasConfig cfg;
	if (activeConfiguration) {
		cfg.enabled = config_get_bool(activeConfiguration, "PortraitCanvas", "Enabled");
		const bool hasNewRec =
			config_has_user_value(activeConfiguration, "PortraitCanvas", "RecordWithMainRecord");
		const bool newRecVal = hasNewRec &&
				       config_get_bool(activeConfiguration, "PortraitCanvas", "RecordWithMainRecord");
		const bool hasLegacyRec =
			config_has_user_value(activeConfiguration, "PortraitCanvas", "SimultaneousRecording");
		const bool legacyRecVal =
			hasLegacyRec && config_get_bool(activeConfiguration, "PortraitCanvas", "SimultaneousRecording");
		cfg.recordWithMainRecord =
			MigratePortraitRecordWithMainRecord(hasNewRec, newRecVal, hasLegacyRec, legacyRecVal);
		cfg.recordWithMainStream =
			config_get_bool(activeConfiguration, "PortraitCanvas", "RecordWithMainStream");
		cfg.streamWithMainStream =
			config_get_bool(activeConfiguration, "PortraitCanvas", "StreamWithMainStream");
		cfg.fitMode = PortraitFitModeFromSaved(
			static_cast<int>(config_get_int(activeConfiguration, "PortraitCanvas", "FitMode")));
		cfg.baseWidth = static_cast<uint32_t>(config_get_uint(activeConfiguration, "PortraitCanvas", "BaseCX"));
		cfg.baseHeight =
			static_cast<uint32_t>(config_get_uint(activeConfiguration, "PortraitCanvas", "BaseCY"));

		auto readStr = [this](const char *key) -> std::string {
			const char *v = config_get_string(activeConfiguration, "PortraitCanvas", key);
			return (v && *v) ? std::string(v) : std::string();
		};
		cfg.recEncoderId = readStr("RecEncoder");
		cfg.recBitrateKbps =
			static_cast<uint32_t>(config_get_uint(activeConfiguration, "PortraitCanvas", "RecBitrateKbps"));
		cfg.recFormat = readStr("RecFormat");
		cfg.recPath = readStr("RecPath");
		cfg.streamServerUrl = readStr("StreamServerUrl");
		cfg.streamKey = readStr("StreamKey");
		cfg.streamEncoderId = readStr("StreamEncoder");
		if (config_has_user_value(activeConfiguration, "PortraitCanvas", "StreamBitrateKbps")) {
			cfg.streamBitrateKbps = ClampCompanionBitrateKbps(
				static_cast<uint32_t>(
					config_get_uint(activeConfiguration, "PortraitCanvas", "StreamBitrateKbps")),
				6000);
		}
		if (config_has_user_value(activeConfiguration, "PortraitCanvas", "StreamAudioTrack")) {
			cfg.streamAudioTrack = ClampCompanionAudioTrack(static_cast<uint32_t>(
				config_get_uint(activeConfiguration, "PortraitCanvas", "StreamAudioTrack")));
		}
	}
	portraitCanvasConfig = cfg;
}

void OBSBasic::SavePortraitCanvasConfig()
{
	if (!activeConfiguration) {
		return;
	}
	config_set_bool(activeConfiguration, "PortraitCanvas", "Enabled", portraitCanvasConfig.enabled);
	config_set_bool(activeConfiguration, "PortraitCanvas", "RecordWithMainRecord",
			portraitCanvasConfig.recordWithMainRecord);
	config_set_bool(activeConfiguration, "PortraitCanvas", "SimultaneousRecording",
			portraitCanvasConfig.recordWithMainRecord);
	config_set_bool(activeConfiguration, "PortraitCanvas", "RecordWithMainStream",
			portraitCanvasConfig.recordWithMainStream);
	config_set_bool(activeConfiguration, "PortraitCanvas", "StreamWithMainStream",
			portraitCanvasConfig.streamWithMainStream);
	config_set_int(activeConfiguration, "PortraitCanvas", "FitMode",
		       static_cast<int64_t>(portraitCanvasConfig.fitMode));
	config_set_uint(activeConfiguration, "PortraitCanvas", "BaseCX", portraitCanvasConfig.baseWidth);
	config_set_uint(activeConfiguration, "PortraitCanvas", "BaseCY", portraitCanvasConfig.baseHeight);
	config_set_string(activeConfiguration, "PortraitCanvas", "RecEncoder",
			  portraitCanvasConfig.recEncoderId.c_str());
	config_set_uint(activeConfiguration, "PortraitCanvas", "RecBitrateKbps", portraitCanvasConfig.recBitrateKbps);
	config_set_string(activeConfiguration, "PortraitCanvas", "RecFormat", portraitCanvasConfig.recFormat.c_str());
	config_set_string(activeConfiguration, "PortraitCanvas", "RecPath", portraitCanvasConfig.recPath.c_str());
	config_set_string(activeConfiguration, "PortraitCanvas", "StreamServerUrl",
			  portraitCanvasConfig.streamServerUrl.c_str());
	config_set_string(activeConfiguration, "PortraitCanvas", "StreamKey", portraitCanvasConfig.streamKey.c_str());
	config_set_string(activeConfiguration, "PortraitCanvas", "StreamEncoder",
			  portraitCanvasConfig.streamEncoderId.c_str());
	config_set_uint(activeConfiguration, "PortraitCanvas", "StreamBitrateKbps",
			portraitCanvasConfig.streamBitrateKbps);
	config_set_uint(activeConfiguration, "PortraitCanvas", "StreamAudioTrack",
			portraitCanvasConfig.streamAudioTrack);
	activeConfiguration.SaveSafe("tmp");
}

void OBSBasic::DetectPortraitConflictingPlugin()
{
	if (portraitPluginDetectionDone) {
		return;
	}
	portraitPluginDetectionDone = true;

	ConflictingVerticalPlugin detected = ConflictingVerticalPlugin::None;
	if (obs_get_module("vertical-canvas") != nullptr) {
		detected = ConflictingVerticalPlugin::AitumVertical;
	} else if (obs_get_module("aitum-stream-suite") != nullptr) {
		detected = ConflictingVerticalPlugin::AitumStreamSuite;
	}

	if (detected == ConflictingVerticalPlugin::None) {
		obs_enum_modules(
			[](void *param, obs_module_t *mod) {
				auto *out = static_cast<ConflictingVerticalPlugin *>(param);
				if (*out != ConflictingVerticalPlugin::None || !mod) {
					return;
				}
				const char *moduleId = obs_get_module_id(mod);
				ConflictingVerticalPlugin m = DetectConflictingVerticalPluginMatch(
					nullptr, obs_get_module_file_name(mod), moduleId);
				if (m == ConflictingVerticalPlugin::None) {
					m = DetectConflictingVerticalPluginMatch(
						nullptr, obs_get_module_binary_path(mod), moduleId);
				}
				if (m != ConflictingVerticalPlugin::None) {
					*out = m;
				}
			},
			&detected);
	}

	portraitDeferredPlugin = detected;
	if (detected != ConflictingVerticalPlugin::None) {
		blog(LOG_INFO,
		     "[Companion Canvas] Detected loaded plugin '%s'; built-in Companion Vertical Canvas is "
		     "automatically paused to avoid duplicate outputs and GPU/encoder contention. Disable or "
		     "uninstall the plugin and restart OBS to re-enable.",
		     ConflictingVerticalPluginDisplayName(detected));
	}
}

void OBSBasic::InitPortraitCanvasDock()
{
	if (!portraitCanvasDock) {
		return;
	}

	DetectPortraitConflictingPlugin();

	QWidget *container = new QWidget(portraitCanvasDock);
	QVBoxLayout *layout = new QVBoxLayout(container);
	layout->setContentsMargins(6, 6, 6, 6);
	layout->setSpacing(6);

	portraitDeferredBanner = new QLabel(container);
	portraitDeferredBanner->setObjectName(QStringLiteral("portraitDeferredBanner"));
	portraitDeferredBanner->setWordWrap(true);
	portraitDeferredBanner->setAlignment(Qt::AlignLeft | Qt::AlignVCenter);
	portraitDeferredBanner->setStyleSheet(
		QStringLiteral("QLabel { padding: 8px; border-radius: 4px; background-color: rgba(240, 140, 46, 0.16); "
			       "border: 1px solid rgba(240, 140, 46, 0.55); }"));
	portraitDeferredBanner->hide();
	layout->addWidget(portraitDeferredBanner);

	portraitPreview = new OBSQTDisplay(container);
	portraitPreview->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Expanding);
	portraitPreview->setMinimumSize(180, 240);
	auto addDisplay = [this](OBSQTDisplay *window) {
		obs_display_add_draw_callback(window->GetDisplay(), OBSBasic::RenderPortraitPreview, this);
		obs_display_set_background_color(window->GetDisplay(), 0x181818);
	};
	connect(portraitPreview.data(), &OBSQTDisplay::DisplayCreated, this, addDisplay);
	layout->addWidget(portraitPreview, 1);

	portraitInfoLabel = new QLabel(container);
	portraitInfoLabel->setAlignment(Qt::AlignCenter);
	layout->addWidget(portraitInfoLabel);

	QHBoxLayout *outputRow = new QHBoxLayout();
	outputRow->setContentsMargins(0, 0, 0, 0);
	outputRow->setSpacing(6);

	portraitRecordButton = new QPushButton(QTStr("Basic.PortraitCanvas.StartRecording"), container);
	portraitRecordButton->setObjectName(QStringLiteral("portraitRecordButton"));
	portraitRecordButton->setCheckable(true);
	connect(portraitRecordButton.data(), &QPushButton::clicked, this, [this]() { ToggleCompanionRecording(); });
	outputRow->addWidget(portraitRecordButton, 1);

	portraitStreamButton = new QPushButton(QTStr("Basic.PortraitCanvas.StartStreaming"), container);
	portraitStreamButton->setObjectName(QStringLiteral("portraitStreamButton"));
	portraitStreamButton->setCheckable(true);
	connect(portraitStreamButton.data(), &QPushButton::clicked, this, [this]() { ToggleCompanionStreaming(); });
	outputRow->addWidget(portraitStreamButton, 1);

	portraitSettingsButton = new QPushButton(container);
	portraitSettingsButton->setObjectName(QStringLiteral("portraitSettingsButton"));
	portraitSettingsButton->setProperty("class", "icon-gear");
	portraitSettingsButton->setIcon(QIcon(QStringLiteral(":/settings/images/settings/general.svg")));
	portraitSettingsButton->setToolTip(QTStr("Basic.PortraitCanvas.SettingsTooltip"));
	portraitSettingsButton->setAccessibleName(QTStr("Basic.PortraitCanvas.SettingsTitle"));
	portraitSettingsButton->setFixedWidth(32);
	connect(portraitSettingsButton.data(), &QPushButton::clicked, this,
		[this]() { OpenPortraitCanvasSettingsDialog(); });
	outputRow->addWidget(portraitSettingsButton);

	layout->addLayout(outputRow);

	portraitEnableCheck = new QCheckBox(QTStr("Basic.PortraitCanvas.Enable"), container);
	connect(portraitEnableCheck.data(), &QCheckBox::toggled, this,
		[this](bool checked) { SetPortraitCanvasEnabled(checked); });
	layout->addWidget(portraitEnableCheck);

	portraitRecordWithStreamCheck = new QCheckBox(QTStr("Basic.PortraitCanvas.RecordWithMainStream"), container);
	connect(portraitRecordWithStreamCheck.data(), &QCheckBox::toggled, this,
		[this](bool checked) { SetPortraitRecordWithMainStream(checked); });
	layout->addWidget(portraitRecordWithStreamCheck);

	portraitRecordWithRecordCheck = new QCheckBox(QTStr("Basic.PortraitCanvas.RecordWithMainRecord"), container);
	connect(portraitRecordWithRecordCheck.data(), &QCheckBox::toggled, this,
		[this](bool checked) { SetPortraitRecordWithMainRecord(checked); });
	layout->addWidget(portraitRecordWithRecordCheck);

	QHBoxLayout *fitRow = new QHBoxLayout();
	fitRow->setContentsMargins(0, 0, 0, 0);
	fitRow->addWidget(new QLabel(QTStr("Basic.PortraitCanvas.Scaling"), container));
	portraitFitCombo = new QComboBox(container);
	portraitFitCombo->addItem(QTStr("Basic.PortraitCanvas.ScaleFill"), static_cast<int>(PortraitFitMode::Fill));
	portraitFitCombo->addItem(QTStr("Basic.PortraitCanvas.ScaleFit"), static_cast<int>(PortraitFitMode::Fit));
	connect(portraitFitCombo.data(), QOverload<int>::of(&QComboBox::currentIndexChanged), this, [this](int index) {
		if (!portraitFitCombo || index < 0) {
			return;
		}
		SetPortraitFitMode(PortraitFitModeFromSaved(portraitFitCombo->itemData(index).toInt()));
	});
	fitRow->addWidget(portraitFitCombo, 1);
	layout->addLayout(fitRow);

	portraitCanvasDock->setWidget(container);
	SyncPortraitCanvasFromProfile();
}

void OBSBasic::RenderPortraitPreview(void *data, uint32_t cx, uint32_t cy)
{
	OBSBasic *window = static_cast<OBSBasic *>(data);
	OBSCanvas canvas = window->GetPortraitCanvas();
	if (!canvas || cx == 0 || cy == 0) {
		return;
	}

	obs_video_info ovi = {};
	if (!obs_canvas_get_video_info(canvas, &ovi) || ovi.base_width == 0 || ovi.base_height == 0) {
		return;
	}

	int x = 0;
	int y = 0;
	float scale = 1.0f;
	GetScaleAndCenterPos(static_cast<int>(ovi.base_width), static_cast<int>(ovi.base_height), static_cast<int>(cx),
			     static_cast<int>(cy), x, y, scale);

	int newCX = static_cast<int>(scale * static_cast<float>(ovi.base_width));
	int newCY = static_cast<int>(scale * static_cast<float>(ovi.base_height));
	if (newCX <= 0 || newCY <= 0) {
		return;
	}

	gs_viewport_push();
	gs_projection_push();
	gs_ortho(0.0f, static_cast<float>(ovi.base_width), 0.0f, static_cast<float>(ovi.base_height), -100.0f, 100.0f);
	gs_set_viewport(x, y, newCX, newCY);
	obs_render_canvas_texture_src_color_only(canvas);
	gs_load_vertexbuffer(nullptr);
	gs_projection_pop();
	gs_viewport_pop();
}

static bool BuildCompanionVideoInfo(const PortraitCanvasConfig &cfg, obs_video_info &companionOvi,
				    CanvasOrientation &outOrient)
{
	obs_video_info mainOvi = {};
	if (!obs_get_video_info(&mainOvi) || mainOvi.base_width == 0 || mainOvi.base_height == 0) {
		return false;
	}

	CompanionCanvasDimensions dims = CompanionDimensionsFromMain(mainOvi.base_width, mainOvi.base_height,
								     mainOvi.output_width, mainOvi.output_height, cfg);
	outOrient = dims.orientation;

	companionOvi = mainOvi;
	companionOvi.base_width = dims.baseWidth;
	companionOvi.base_height = dims.baseHeight;
	companionOvi.output_width = dims.outputWidth;
	companionOvi.output_height = dims.outputHeight;
	return true;
}

static OBSCanvas FindExistingCompanionCanvas(const std::vector<OBS::Canvas> &canvases)
{
	for (const auto &existing : canvases) {
		const char *name = obs_canvas_get_name(existing);
		if (name && (strcmp(name, "Portrait") == 0 || strcmp(name, "Landscape") == 0)) {
			return OBSCanvas(existing);
		}
	}
	return nullptr;
}

void OBSBasic::SetPortraitCanvasEnabled(bool enabled)
{
	if (!portraitPluginDetectionDone || IsPortraitCanvasDeferredByPlugin()) {
		UpdatePortraitCanvasDockUI();
		return;
	}
	if (outputHandler && (outputHandler->CompanionRecordingActive() || outputHandler->CompanionStreamingActive())) {
		UpdatePortraitCanvasDockUI();
		return;
	}

	portraitCanvasConfig.enabled = enabled;
	SavePortraitCanvasConfig();

	if (!enabled) {
		OBSCanvas existing = GetPortraitCanvas();
		ClearPortraitCanvasMirror();
		portraitCanvas = nullptr;
		if (existing) {
			RemoveCanvas(existing);
		}
		UpdatePortraitCanvasDockUI();
		return;
	}

	obs_video_info companionOvi = {};
	if (!BuildCompanionVideoInfo(portraitCanvasConfig, companionOvi, portraitCompanionOrientation)) {
		UpdatePortraitCanvasDockUI();
		return;
	}

	const char *targetName = CompanionCanvasName(portraitCompanionOrientation);
	OBSCanvas canvas = GetPortraitCanvas();
	if (!canvas) {
		canvas = FindExistingCompanionCanvas(canvases);
	}

	if (!canvas) {
		/* ACTIVATE | SCENE_REF without MIX_AUDIO: sources render and activate
		 * on the companion canvas, Enhanced Broadcasting sees it as a
		 * non-ephemeral canvas, and audio is never double-mixed with main. */
		const OBS::Canvas &added = AddCanvas(targetName, &companionOvi, ACTIVATE | SCENE_REF);
		canvas = OBSCanvas(added);
	} else {
		obs_canvas_set_name(canvas, targetName);
		obs_canvas_reset_video(canvas, &companionOvi);
	}

	if (canvas) {
		portraitCanvas = OBSGetWeakRef(canvas);
		UpdatePortraitCanvasSource();
	}
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::SetPortraitFitMode(PortraitFitMode mode)
{
	if (IsPortraitCanvasDeferredByPlugin() || portraitCanvasConfig.fitMode == mode) {
		return;
	}
	portraitCanvasConfig.fitMode = mode;
	SavePortraitCanvasConfig();
	UpdatePortraitCanvasSource();
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::SetPortraitRecordWithMainStream(bool enabled)
{
	if (IsPortraitCanvasDeferredByPlugin() || portraitCanvasConfig.recordWithMainStream == enabled) {
		return;
	}
	portraitCanvasConfig.recordWithMainStream = enabled;
	SavePortraitCanvasConfig();
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::SetPortraitRecordWithMainRecord(bool enabled)
{
	if (IsPortraitCanvasDeferredByPlugin() || portraitCanvasConfig.recordWithMainRecord == enabled) {
		return;
	}
	portraitCanvasConfig.recordWithMainRecord = enabled;
	SavePortraitCanvasConfig();
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::SetPortraitStreamWithMainStream(bool enabled)
{
	if (IsPortraitCanvasDeferredByPlugin() || portraitCanvasConfig.streamWithMainStream == enabled) {
		return;
	}
	portraitCanvasConfig.streamWithMainStream = enabled;
	SavePortraitCanvasConfig();
	UpdatePortraitCanvasDockUI();
}

static void PopulateCompanionEncoderCombo(QComboBox *combo, const std::string &currentId)
{
	combo->addItem(QTStr("Basic.PortraitCanvas.Settings.InheritMain"), QString());
	size_t idx = 0;
	const char *encId = nullptr;
	while (obs_enum_encoder_types(idx++, &encId)) {
		if (!encId || obs_get_encoder_type(encId) != OBS_ENCODER_VIDEO) {
			continue;
		}
		const uint32_t caps = obs_get_encoder_caps(encId);
		if ((caps & (OBS_ENCODER_CAP_DEPRECATED | OBS_ENCODER_CAP_INTERNAL)) != 0) {
			continue;
		}
		const char *dispName = obs_encoder_get_display_name(encId);
		QString label = (dispName && *dispName) ? QString("%1 (%2)").arg(QT_UTF8(dispName), QT_UTF8(encId))
							: QT_UTF8(encId);
		combo->addItem(label, QT_UTF8(encId));
	}
	const int found = combo->findData(QT_UTF8(currentId.c_str()));
	if (found >= 0) {
		combo->setCurrentIndex(found);
	} else if (!currentId.empty()) {
		combo->addItem(QT_UTF8(currentId.c_str()), QT_UTF8(currentId.c_str()));
		combo->setCurrentIndex(combo->count() - 1);
	}
}

struct PortraitSettingsWidgets {
	QComboBox *resCombo = nullptr;
	QComboBox *fitCombo = nullptr;
	QCheckBox *recWithStreamCheck = nullptr;
	QCheckBox *recWithRecCheck = nullptr;
	QCheckBox *streamWithStreamCheck = nullptr;
	QComboBox *recEncCombo = nullptr;
	QSpinBox *recBitrateSpin = nullptr;
	QComboBox *recFormatCombo = nullptr;
	QLineEdit *recPathEdit = nullptr;
	QLineEdit *streamUrlEdit = nullptr;
	QLineEdit *streamKeyEdit = nullptr;
	QComboBox *streamEncCombo = nullptr;
	QSpinBox *streamBitrateSpin = nullptr;
	QSpinBox *streamAudioSpin = nullptr;
};

static QGroupBox *BuildPortraitVideoSettingsGroup(QDialog *dlg, const PortraitCanvasConfig &cfg, bool videoBusy,
						  PortraitSettingsWidgets &w)
{
	auto *group = new QGroupBox(QTStr("Basic.PortraitCanvas.Settings.CanvasVideo"), dlg);
	auto *form = new QFormLayout(group);

	w.resCombo = new QComboBox(group);
	w.resCombo->addItem(QTStr("Basic.PortraitCanvas.Settings.ResolutionAuto"), QSize(0, 0));
	w.resCombo->addItem(QStringLiteral("1080 x 1920 (9:16)"), QSize(1080, 1920));
	w.resCombo->addItem(QStringLiteral("720 x 1280 (9:16)"), QSize(720, 1280));
	w.resCombo->addItem(QStringLiteral("1920 x 1080 (16:9)"), QSize(1920, 1080));
	w.resCombo->addItem(QStringLiteral("1080 x 1080 (1:1)"), QSize(1080, 1080));
	const QSize savedRes(static_cast<int>(cfg.baseWidth), static_cast<int>(cfg.baseHeight));
	int resIdx = w.resCombo->findData(savedRes);
	if (resIdx < 0 && savedRes.width() > 0 && savedRes.height() > 0) {
		w.resCombo->addItem(QString("%1 x %2").arg(savedRes.width()).arg(savedRes.height()), savedRes);
		resIdx = w.resCombo->count() - 1;
	}
	w.resCombo->setCurrentIndex(resIdx >= 0 ? resIdx : 0);
	w.resCombo->setEnabled(!videoBusy);
	form->addRow(QTStr("Basic.PortraitCanvas.Settings.Resolution"), w.resCombo);

	w.fitCombo = new QComboBox(group);
	w.fitCombo->addItem(QTStr("Basic.PortraitCanvas.ScaleFill"), static_cast<int>(PortraitFitMode::Fill));
	w.fitCombo->addItem(QTStr("Basic.PortraitCanvas.ScaleFit"), static_cast<int>(PortraitFitMode::Fit));
	w.fitCombo->setCurrentIndex(w.fitCombo->findData(static_cast<int>(cfg.fitMode)));
	form->addRow(QTStr("Basic.PortraitCanvas.Scaling"), w.fitCombo);
	return group;
}

static QGroupBox *BuildPortraitLinkedTriggersGroup(QDialog *dlg, const PortraitCanvasConfig &cfg,
						   PortraitSettingsWidgets &w)
{
	auto *group = new QGroupBox(QTStr("Basic.PortraitCanvas.Settings.LinkedTriggers"), dlg);
	auto *layout = new QVBoxLayout(group);
	w.recWithStreamCheck = new QCheckBox(QTStr("Basic.PortraitCanvas.RecordWithMainStream"), group);
	w.recWithStreamCheck->setChecked(cfg.recordWithMainStream);
	layout->addWidget(w.recWithStreamCheck);

	w.recWithRecCheck = new QCheckBox(QTStr("Basic.PortraitCanvas.RecordWithMainRecord"), group);
	w.recWithRecCheck->setChecked(cfg.recordWithMainRecord);
	layout->addWidget(w.recWithRecCheck);

	w.streamWithStreamCheck = new QCheckBox(QTStr("Basic.PortraitCanvas.StreamWithMainStream"), group);
	w.streamWithStreamCheck->setChecked(cfg.streamWithMainStream);
	layout->addWidget(w.streamWithStreamCheck);
	return group;
}

static QGroupBox *BuildPortraitRecordingSettingsGroup(QDialog *dlg, const PortraitCanvasConfig &cfg,
						      PortraitSettingsWidgets &w)
{
	auto *group = new QGroupBox(QTStr("Basic.PortraitCanvas.Settings.Recording"), dlg);
	auto *form = new QFormLayout(group);

	w.recEncCombo = new QComboBox(group);
	PopulateCompanionEncoderCombo(w.recEncCombo, cfg.recEncoderId);
	form->addRow(QTStr("Basic.PortraitCanvas.Settings.Encoder"), w.recEncCombo);

	w.recBitrateSpin = new QSpinBox(group);
	w.recBitrateSpin->setRange(0, 50000);
	w.recBitrateSpin->setSingleStep(500);
	w.recBitrateSpin->setSpecialValueText(QTStr("Basic.PortraitCanvas.Settings.InheritMain"));
	w.recBitrateSpin->setSuffix(QStringLiteral(" Kbps"));
	w.recBitrateSpin->setValue(static_cast<int>(cfg.recBitrateKbps));
	form->addRow(QTStr("Basic.PortraitCanvas.Settings.Bitrate"), w.recBitrateSpin);

	w.recFormatCombo = new QComboBox(group);
	w.recFormatCombo->addItem(QTStr("Basic.PortraitCanvas.Settings.InheritMain"), QString());
	w.recFormatCombo->addItem(QStringLiteral("Hybrid MP4 (.mp4)"), QStringLiteral("hybrid_mp4"));
	w.recFormatCombo->addItem(QStringLiteral("Matroska Video (.mkv)"), QStringLiteral("mkv"));
	w.recFormatCombo->addItem(QStringLiteral("MPEG-4 (.mp4)"), QStringLiteral("mp4"));
	w.recFormatCombo->addItem(QStringLiteral("Hybrid MOV (.mov)"), QStringLiteral("hybrid_mov"));
	const int fmtIdx = w.recFormatCombo->findData(QT_UTF8(cfg.recFormat.c_str()));
	w.recFormatCombo->setCurrentIndex(fmtIdx >= 0 ? fmtIdx : 0);
	form->addRow(QTStr("Basic.PortraitCanvas.Settings.Format"), w.recFormatCombo);

	auto *recPathRow = new QHBoxLayout();
	w.recPathEdit = new QLineEdit(QT_UTF8(cfg.recPath.c_str()), group);
	w.recPathEdit->setPlaceholderText(QTStr("Basic.PortraitCanvas.Settings.InheritMainPath"));
	auto *recPathBrowse = new QPushButton(QTStr("Browse"), group);
	QObject::connect(recPathBrowse, &QPushButton::clicked, dlg, [dlg, edit = w.recPathEdit]() {
		QString chosen = SelectDirectory(dlg, QTStr("Basic.PortraitCanvas.Settings.SavePath"), edit->text());
		if (!chosen.isEmpty()) {
			edit->setText(chosen);
		}
	});
	recPathRow->addWidget(w.recPathEdit, 1);
	recPathRow->addWidget(recPathBrowse);
	form->addRow(QTStr("Basic.PortraitCanvas.Settings.SavePath"), recPathRow);
	return group;
}

static QGroupBox *BuildPortraitStreamingSettingsGroup(QDialog *dlg, const PortraitCanvasConfig &cfg,
						      PortraitSettingsWidgets &w)
{
	auto *group = new QGroupBox(QTStr("Basic.PortraitCanvas.Settings.Streaming"), dlg);
	auto *form = new QFormLayout(group);

	w.streamUrlEdit = new QLineEdit(QT_UTF8(cfg.streamServerUrl.c_str()), group);
	w.streamUrlEdit->setPlaceholderText(QStringLiteral("rtmp://a.rtmp.youtube.com/live2"));
	form->addRow(QTStr("Basic.PortraitCanvas.Settings.StreamServer"), w.streamUrlEdit);

	auto *streamKeyRow = new QHBoxLayout();
	w.streamKeyEdit = new QLineEdit(QT_UTF8(cfg.streamKey.c_str()), group);
	w.streamKeyEdit->setEchoMode(QLineEdit::Password);
	auto *streamKeyShowBtn = new QPushButton(QTStr("Show"), group);
	streamKeyShowBtn->setCheckable(true);
	QObject::connect(streamKeyShowBtn, &QPushButton::toggled, dlg,
			 [edit = w.streamKeyEdit, btn = streamKeyShowBtn](bool show) {
				 edit->setEchoMode(show ? QLineEdit::Normal : QLineEdit::Password);
				 btn->setText(show ? QTStr("Hide") : QTStr("Show"));
			 });
	streamKeyRow->addWidget(w.streamKeyEdit, 1);
	streamKeyRow->addWidget(streamKeyShowBtn);
	form->addRow(QTStr("Basic.PortraitCanvas.Settings.StreamKey"), streamKeyRow);

	w.streamEncCombo = new QComboBox(group);
	PopulateCompanionEncoderCombo(w.streamEncCombo, cfg.streamEncoderId);
	form->addRow(QTStr("Basic.PortraitCanvas.Settings.Encoder"), w.streamEncCombo);

	w.streamBitrateSpin = new QSpinBox(group);
	w.streamBitrateSpin->setRange(500, 50000);
	w.streamBitrateSpin->setSingleStep(500);
	w.streamBitrateSpin->setSuffix(QStringLiteral(" Kbps"));
	w.streamBitrateSpin->setValue(static_cast<int>(ClampCompanionBitrateKbps(cfg.streamBitrateKbps, 6000)));
	form->addRow(QTStr("Basic.PortraitCanvas.Settings.Bitrate"), w.streamBitrateSpin);

	w.streamAudioSpin = new QSpinBox(group);
	w.streamAudioSpin->setRange(1, 6);
	w.streamAudioSpin->setValue(static_cast<int>(ClampCompanionAudioTrack(cfg.streamAudioTrack)));
	form->addRow(QTStr("Basic.PortraitCanvas.Settings.AudioTrack"), w.streamAudioSpin);
	return group;
}

static bool ApplyPortraitSettingsFromWidgets(const PortraitSettingsWidgets &w, bool canApplyResolution,
					     PortraitCanvasConfig &cfg)
{
	const QSize chosenRes = w.resCombo->currentData().toSize();
	const uint32_t newW = chosenRes.width() > 0 ? AlignEvenCanvasDim(static_cast<uint32_t>(chosenRes.width())) : 0u;
	const uint32_t newH = chosenRes.height() > 0 ? AlignEvenCanvasDim(static_cast<uint32_t>(chosenRes.height()))
						     : 0u;
	const bool resolutionChanged = (newW != cfg.baseWidth || newH != cfg.baseHeight);
	if (canApplyResolution) {
		cfg.baseWidth = newW;
		cfg.baseHeight = newH;
	}
	cfg.fitMode = PortraitFitModeFromSaved(w.fitCombo->currentData().toInt());
	cfg.recordWithMainStream = w.recWithStreamCheck->isChecked();
	cfg.recordWithMainRecord = w.recWithRecCheck->isChecked();
	cfg.streamWithMainStream = w.streamWithStreamCheck->isChecked();
	cfg.recEncoderId = QT_TO_UTF8(w.recEncCombo->currentData().toString());
	cfg.recBitrateKbps = static_cast<uint32_t>(w.recBitrateSpin->value());
	cfg.recFormat = QT_TO_UTF8(w.recFormatCombo->currentData().toString());
	cfg.recPath = QT_TO_UTF8(w.recPathEdit->text().trimmed());
	cfg.streamServerUrl = QT_TO_UTF8(w.streamUrlEdit->text().trimmed());
	cfg.streamKey = QT_TO_UTF8(w.streamKeyEdit->text());
	cfg.streamEncoderId = QT_TO_UTF8(w.streamEncCombo->currentData().toString());
	cfg.streamBitrateKbps = ClampCompanionBitrateKbps(static_cast<uint32_t>(w.streamBitrateSpin->value()), 6000);
	cfg.streamAudioTrack = ClampCompanionAudioTrack(static_cast<uint32_t>(w.streamAudioSpin->value()));
	return resolutionChanged && canApplyResolution;
}

static bool IsCompanionVideoBusy(BasicOutputHandler *outputHandler)
{
	return obs_video_active() ||
	       (outputHandler && (outputHandler->Active() || outputHandler->CompanionRecordingActive() ||
				  outputHandler->CompanionStreamingActive()));
}

void OBSBasic::OpenPortraitCanvasSettingsDialog()
{
	if (IsPortraitCanvasDeferredByPlugin() || portraitSettingsDialogOpen) {
		return;
	}
	portraitSettingsDialogOpen = true;
	struct ResetGuard {
		bool &flag;
		~ResetGuard() { flag = false; }
	} dialogGuard{portraitSettingsDialogOpen};

	const bool videoBusyAtOpen = IsCompanionVideoBusy(outputHandler.get());

	QDialog dlg(this);
	dlg.setWindowTitle(QTStr("Basic.PortraitCanvas.SettingsTitle"));
	dlg.setMinimumWidth(460);

	auto *root = new QVBoxLayout(&dlg);
	root->setSpacing(10);

	PortraitSettingsWidgets w;
	root->addWidget(BuildPortraitVideoSettingsGroup(&dlg, portraitCanvasConfig, videoBusyAtOpen, w));
	root->addWidget(BuildPortraitLinkedTriggersGroup(&dlg, portraitCanvasConfig, w));
	root->addWidget(BuildPortraitRecordingSettingsGroup(&dlg, portraitCanvasConfig, w));
	root->addWidget(BuildPortraitStreamingSettingsGroup(&dlg, portraitCanvasConfig, w));

	auto *buttons = new QDialogButtonBox(QDialogButtonBox::Ok | QDialogButtonBox::Cancel, &dlg);
	connect(buttons, &QDialogButtonBox::accepted, &dlg, [&dlg, edit = w.recPathEdit]() {
		const QString customPath = edit->text().trimmed();
		if (!customPath.isEmpty() && !QDir(customPath).exists()) {
			OBSMessageBox::warning(&dlg, QTStr("Basic.PortraitCanvas.SettingsTitle"),
					       QTStr("Basic.PortraitCanvas.RecordPathInvalid"));
			return;
		}
		dlg.accept();
	});
	connect(buttons, &QDialogButtonBox::rejected, &dlg, &QDialog::reject);
	root->addWidget(buttons);

	if (dlg.exec() != QDialog::Accepted) {
		return;
	}

	if (IsPortraitCanvasDeferredByPlugin()) {
		UpdatePortraitCanvasDockUI();
		return;
	}

	const bool canApplyResolution = !videoBusyAtOpen && !IsCompanionVideoBusy(outputHandler.get());
	const bool syncVideo = ApplyPortraitSettingsFromWidgets(w, canApplyResolution, portraitCanvasConfig);
	SavePortraitCanvasConfig();
	if (syncVideo) {
		SyncPortraitCanvasVideo();
	} else {
		UpdatePortraitCanvasSource();
		UpdatePortraitCanvasDockUI();
	}
}

void OBSBasic::ToggleCompanionStreaming()
{
	if (!outputHandler || IsPortraitCanvasDeferredByPlugin()) {
		UpdatePortraitCanvasDockUI();
		return;
	}
	if (outputHandler->CompanionStreamingActive()) {
		outputHandler->StopCompanionStreaming(false);
		UpdatePortraitCanvasDockUI();
		return;
	}
	if (!portraitCanvasConfig.enabled) {
		UpdatePortraitCanvasDockUI();
		return;
	}
	if (disableOutputsRef) {
		LogOutputStartRefused("Companion Streaming");
		UpdatePortraitCanvasDockUI();
		return;
	}
	if (!IsValidCompanionStreamUrl(portraitCanvasConfig.streamServerUrl)) {
		ShowStatusBarMessage(QTStr("Basic.PortraitCanvas.StreamUrlInvalid"));
		OpenPortraitCanvasSettingsDialog();
		UpdatePortraitCanvasDockUI();
		return;
	}
	outputHandler->StartCompanionStreaming(true);
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::OnCompanionStreamingStarted(obs_output_t *output, bool linked)
{
	if (ui && ui->statusbar) {
		ui->statusbar->CompanionStreamingStarted(output, linked);
	}
	OnActivate();
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::OnCompanionStreamingConnected(obs_output_t *output)
{
	if (!outputHandler || !outputHandler->companionStreamingActive ||
	    outputHandler->companionStreamOutput != output) {
		return;
	}
	if (ui && ui->statusbar) {
		ui->statusbar->CompanionStreamingStarted(output, outputHandler->CompanionStreamingLinked());
	}
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::OnCompanionStreamingStopped(obs_output_t *stoppingOutput, int code, const QString &last_error)
{
	if (!outputHandler || !outputHandler->FinalizeCompanionStreamingStop(stoppingOutput, code)) {
		return;
	}

	if (ui && ui->statusbar) {
		ui->statusbar->CompanionStreamingStopped();
	}

	if (code != OBS_OUTPUT_SUCCESS) {
		QString reason = last_error.isEmpty() ? QTStr("Output.StartFailedGeneric") : last_error;
		ShowStatusBarMessage(QTStr("Basic.PortraitCanvas.StreamFailed").arg(reason));
	}

	OnDeactivate();
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::OnCompanionStreamingFailed(const QString &reason)
{
	ShowStatusBarMessage(QTStr("Basic.PortraitCanvas.StreamFailed").arg(reason));
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::ToggleCompanionRecording()
{
	if (!outputHandler || IsPortraitCanvasDeferredByPlugin()) {
		UpdatePortraitCanvasDockUI();
		return;
	}
	if (outputHandler->CompanionRecordingActive()) {
		outputHandler->StopCompanionRecording(false);
		UpdatePortraitCanvasDockUI();
		return;
	}
	if (!portraitCanvasConfig.enabled) {
		UpdatePortraitCanvasDockUI();
		return;
	}
	if (disableOutputsRef) {
		LogOutputStartRefused("Companion Recording");
		UpdatePortraitCanvasDockUI();
		return;
	}
	if (!portraitCanvasConfig.recPath.empty()) {
		if (!QDir(QT_UTF8(portraitCanvasConfig.recPath.c_str())).exists()) {
			ShowStatusBarMessage(QTStr("Basic.PortraitCanvas.RecordPathInvalid"));
			UpdatePortraitCanvasDockUI();
			return;
		}
		if (record_disk_space_low(RECORD_DISK_CHECK_START, false, portraitCanvasConfig.recPath.c_str(),
					  os_get_free_disk_space)) {
			DiskSpaceMessage();
			UpdatePortraitCanvasDockUI();
			return;
		}
	} else {
		if (!OutputPathValid()) {
			OutputPathInvalidMessage();
			UpdatePortraitCanvasDockUI();
			return;
		}
		if (LowDiskSpace(RECORD_DISK_CHECK_START)) {
			DiskSpaceMessage();
			UpdatePortraitCanvasDockUI();
			return;
		}
	}
	outputHandler->StartCompanionRecording({}, CompanionRecordTrigger::Manual);
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::OnCompanionRecordingStarted(obs_output_t *output, bool linked)
{
	if (ui && ui->statusbar) {
		ui->statusbar->CompanionRecordingStarted(output, linked);
	}
	OnActivate();
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::OnCompanionRecordingStopped(obs_output_t *stoppingOutput, int code, const QString &last_error)
{
	std::string savedPath;
	if (!outputHandler || !outputHandler->FinalizeCompanionRecordingStop(stoppingOutput, code, savedPath)) {
		return;
	}

	if (ui && ui->statusbar) {
		ui->statusbar->CompanionRecordingStopped();
	}

	if (code != OBS_OUTPUT_SUCCESS) {
		QString reason = last_error.isEmpty() ? QTStr("Output.StartFailedGeneric") : last_error;
		ShowStatusBarMessage(QTStr("Basic.PortraitCanvas.RecordFailed").arg(reason));
	} else if (!savedPath.empty()) {
		const QString pathStr = QT_UTF8(savedPath.c_str());
		ShowStatusBarMessage(QTStr("Basic.PortraitCanvas.RecordSavedTo").arg(pathStr));
		AutoRemux(pathStr, true);
	}

	OnDeactivate();
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::OnCompanionRecordingFailed(const QString &reason)
{
	ShowStatusBarMessage(QTStr("Basic.PortraitCanvas.RecordFailed").arg(reason));
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::OnCompanionRecordingPaused(bool paused)
{
	if (ui && ui->statusbar) {
		if (paused) {
			ui->statusbar->CompanionRecordingPaused();
		} else {
			ui->statusbar->CompanionRecordingUnpaused();
		}
	}
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::SyncPortraitCanvasFromProfile()
{
	LoadPortraitCanvasConfig();
	if (!portraitPluginDetectionDone || IsPortraitCanvasDeferredByPlugin()) {
		/* Non-destructive deferral (#7475): before plugins finish loading or
		 * when a conflicting vertical plugin is active, keep saved profile
		 * config and any loaded companion canvas scenes intact without
		 * allocating a video mix. */
		ClearPortraitCanvasMirror();
		portraitCanvas = nullptr;
		UpdatePortraitCanvasDockUI();
		return;
	}
	if (portraitCanvasConfig.enabled) {
		SetPortraitCanvasEnabled(true);
	} else {
		OBSCanvas existing = GetPortraitCanvas();
		ClearPortraitCanvasMirror();
		portraitCanvas = nullptr;
		if (existing) {
			RemoveCanvas(existing);
		}
		UpdatePortraitCanvasDockUI();
	}
}

void OBSBasic::SyncPortraitCanvasVideo()
{
	if (!portraitPluginDetectionDone || IsPortraitCanvasDeferredByPlugin() || !portraitCanvasConfig.enabled) {
		UpdatePortraitCanvasDockUI();
		return;
	}

	OBSCanvas canvas = GetPortraitCanvas();
	if (!canvas) {
		SetPortraitCanvasEnabled(true);
		return;
	}

	obs_video_info companionOvi = {};
	if (!BuildCompanionVideoInfo(portraitCanvasConfig, companionOvi, portraitCompanionOrientation)) {
		return;
	}

	obs_canvas_set_name(canvas, CompanionCanvasName(portraitCompanionOrientation));
	obs_canvas_reset_video(canvas, &companionOvi);
	UpdatePortraitCanvasSource();
	UpdatePortraitCanvasDockUI();
}

static void ApplyPortraitMirrorBounds(obs_sceneitem_t *item, uint32_t baseWidth, uint32_t baseHeight,
				      PortraitFitMode fitMode)
{
	if (!item) {
		return;
	}
	CompanionBoundsLayout layout = CompanionItemBounds(baseWidth, baseHeight, fitMode);
	struct vec2 pos = {0.0f, 0.0f};
	struct vec2 bounds = {layout.boundsX, layout.boundsY};
	obs_sceneitem_set_pos(item, &pos);
	obs_sceneitem_set_alignment(item, OBS_ALIGN_TOP | OBS_ALIGN_LEFT);
	obs_sceneitem_set_bounds_type(item, layout.scaleOuter ? OBS_BOUNDS_SCALE_OUTER : OBS_BOUNDS_SCALE_INNER);
	obs_sceneitem_set_bounds_alignment(item, OBS_ALIGN_CENTER);
	obs_sceneitem_set_bounds(item, &bounds);
}

void OBSBasic::UpdatePortraitCanvasSource()
{
	if (!portraitPluginDetectionDone || IsPortraitCanvasDeferredByPlugin()) {
		return;
	}
	OBSCanvas canvas = GetPortraitCanvas();
	if (!canvas) {
		return;
	}

	OBSSource liveScene = IsPreviewProgramMode() ? GetProgramSource() : GetCurrentSceneSource();
	if (!liveScene) {
		liveScene = GetCurrentSceneSource();
	}
	if (!liveScene) {
		ClearPortraitCanvasMirror();
		return;
	}

	obs_video_info ovi = {};
	if (!obs_canvas_get_video_info(canvas, &ovi) || ovi.base_width == 0 || ovi.base_height == 0) {
		return;
	}

	if (!portraitMirrorScene) {
		portraitMirrorScene = obs_scene_create_private("obs_companion_canvas_mirror");
	}
	if (!portraitMirrorScene) {
		return;
	}

	if (portraitMirrorItem && obs_sceneitem_get_source(portraitMirrorItem) != liveScene) {
		obs_sceneitem_remove(portraitMirrorItem);
		portraitMirrorItem = nullptr;
	}

	if (!portraitMirrorItem) {
		portraitMirrorItem = obs_scene_add(portraitMirrorScene, liveScene);
	}

	ApplyPortraitMirrorBounds(portraitMirrorItem, ovi.base_width, ovi.base_height, portraitCanvasConfig.fitMode);
	obs_canvas_set_channel(canvas, 0, obs_scene_get_source(portraitMirrorScene));
}

static QString FormatPortraitCanvasStatus(obs_canvas_t *canvas, CanvasOrientation orient, bool companionRecActive,
					  bool companionRecLinked, bool companionStreamActive,
					  bool companionStreamLinked)
{
	obs_video_info ovi = {};
	if (!canvas || !obs_canvas_get_video_info(canvas, &ovi) || ovi.base_width == 0 || ovi.base_height == 0) {
		return QTStr("Basic.PortraitCanvas.Inactive");
	}
	QString text =
		QString("%1: %2x%3").arg(QT_UTF8(CompanionCanvasName(orient))).arg(ovi.base_width).arg(ovi.base_height);
	if (companionStreamActive) {
		text += companionStreamLinked ? QStringLiteral("  [LIVE · Linked]") : QStringLiteral("  [LIVE]");
	}
	if (companionRecActive) {
		text += companionRecLinked ? QStringLiteral("  [REC · Linked]") : QStringLiteral("  [REC]");
	}
	return text;
}

static void UpdateCompanionRecordButton(QPushButton *button, bool enabled, bool active, CanvasOrientation orientation)
{
	if (!button) {
		return;
	}
	QSignalBlocker block(button);
	button->setChecked(active);
	button->setEnabled(enabled);
	if (orientation == CanvasOrientation::Landscape) {
		button->setText(active ? QTStr("Basic.PortraitCanvas.StopLandscapeRecording")
				       : QTStr("Basic.PortraitCanvas.StartLandscapeRecording"));
	} else {
		button->setText(active ? QTStr("Basic.PortraitCanvas.StopRecording")
				       : QTStr("Basic.PortraitCanvas.StartRecording"));
	}
}

static void UpdatePortraitDeferredBanner(QLabel *banner, bool deferred, ConflictingVerticalPlugin plugin)
{
	if (!banner) {
		return;
	}
	if (!deferred) {
		banner->hide();
		return;
	}
	const QString pluginName = QT_UTF8(ConflictingVerticalPluginDisplayName(plugin));
	banner->setText(QTStr("Basic.PortraitCanvas.DeferredByPlugin").arg(pluginName));
	banner->show();
}

static void SetPortraitCheckBoxState(QCheckBox *box, bool checked, bool enabled)
{
	if (!box) {
		return;
	}
	QSignalBlocker block(box);
	box->setChecked(checked);
	box->setEnabled(enabled);
}

static void UpdateCompanionStreamButton(QPushButton *button, bool enabled, bool active, CanvasOrientation orientation)
{
	if (!button) {
		return;
	}
	QSignalBlocker block(button);
	button->setChecked(active);
	button->setEnabled(enabled);
	const char *key =
		orientation == CanvasOrientation::Landscape
			? (active ? "Basic.PortraitCanvas.StopLandscapeStreaming"
				  : "Basic.PortraitCanvas.StartLandscapeStreaming")
			: (active ? "Basic.PortraitCanvas.StopStreaming" : "Basic.PortraitCanvas.StartStreaming");
	button->setText(QTStr(key));
}

static void UpdatePortraitInfoLabelUI(QLabel *label, bool deferred, ConflictingVerticalPlugin plugin,
				      obs_canvas_t *canvas, CanvasOrientation orientation, bool recActive,
				      bool recLinked, bool streamActive, bool streamLinked)
{
	if (!label) {
		return;
	}
	if (deferred) {
		const QString pluginName = QT_UTF8(ConflictingVerticalPluginDisplayName(plugin));
		label->setText(QTStr("Basic.PortraitCanvas.DeferredStatus").arg(pluginName));
		return;
	}
	label->setText(
		FormatPortraitCanvasStatus(canvas, orientation, recActive, recLinked, streamActive, streamLinked));
}

void OBSBasic::UpdatePortraitCanvasDockUI()
{
	const bool deferred = IsPortraitCanvasDeferredByPlugin();
	const bool effectiveEnabled = IsCompanionCanvasEffectivelyEnabled(portraitCanvasConfig, deferred);
	const bool companionRecActive = !deferred && outputHandler && outputHandler->CompanionRecordingActive();
	const bool companionRecLinked = !deferred && outputHandler && outputHandler->CompanionRecordingLinked();
	const bool companionStreamActive = !deferred && outputHandler && outputHandler->CompanionStreamingActive();
	const bool companionStreamLinked = !deferred && outputHandler && outputHandler->CompanionStreamingLinked();
	const bool anyCompanionOutput = companionRecActive || companionStreamActive;

	UpdatePortraitDeferredBanner(portraitDeferredBanner, deferred, portraitDeferredPlugin);
	UpdateCompanionRecordButton(portraitRecordButton, effectiveEnabled, companionRecActive,
				    portraitCompanionOrientation);
	UpdateCompanionStreamButton(portraitStreamButton, effectiveEnabled, companionStreamActive,
				    portraitCompanionOrientation);
	if (portraitSettingsButton) {
		portraitSettingsButton->setEnabled(!deferred);
	}
	SetPortraitCheckBoxState(portraitEnableCheck, portraitCanvasConfig.enabled, !deferred && !anyCompanionOutput);
	SetPortraitCheckBoxState(portraitRecordWithStreamCheck, portraitCanvasConfig.recordWithMainStream,
				 effectiveEnabled);
	SetPortraitCheckBoxState(portraitRecordWithRecordCheck, portraitCanvasConfig.recordWithMainRecord,
				 effectiveEnabled);
	if (portraitFitCombo) {
		QSignalBlocker block(portraitFitCombo);
		const int idx = portraitFitCombo->findData(static_cast<int>(portraitCanvasConfig.fitMode));
		if (idx >= 0) {
			portraitFitCombo->setCurrentIndex(idx);
		}
		portraitFitCombo->setEnabled(effectiveEnabled);
	}
	OBSCanvas canvas = GetPortraitCanvas();
	UpdatePortraitInfoLabelUI(portraitInfoLabel, deferred, portraitDeferredPlugin, canvas,
				  portraitCompanionOrientation, companionRecActive, companionRecLinked,
				  companionStreamActive, companionStreamLinked);
	if (ui && ui->statusbar) {
		const QString label = portraitCompanionOrientation == CanvasOrientation::Landscape
					      ? QTStr("Basic.StatusBar.CompanionLandscape")
					      : QTStr("Basic.StatusBar.CompanionVertical");
		ui->statusbar->SetCompanionCanvasVisible(effectiveEnabled, label);
	}
}
