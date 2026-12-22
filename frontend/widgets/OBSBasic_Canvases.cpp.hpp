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
		cfg.fitMode = PortraitFitModeFromSaved(
			static_cast<int>(config_get_int(activeConfiguration, "PortraitCanvas", "FitMode")));
		cfg.baseWidth = static_cast<uint32_t>(config_get_uint(activeConfiguration, "PortraitCanvas", "BaseCX"));
		cfg.baseHeight =
			static_cast<uint32_t>(config_get_uint(activeConfiguration, "PortraitCanvas", "BaseCY"));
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
	config_set_int(activeConfiguration, "PortraitCanvas", "FitMode",
		       static_cast<int64_t>(portraitCanvasConfig.fitMode));
	config_set_uint(activeConfiguration, "PortraitCanvas", "BaseCX", portraitCanvasConfig.baseWidth);
	config_set_uint(activeConfiguration, "PortraitCanvas", "BaseCY", portraitCanvasConfig.baseHeight);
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

	portraitRecordButton = new QPushButton(QTStr("Basic.PortraitCanvas.StartRecording"), container);
	portraitRecordButton->setObjectName(QStringLiteral("portraitRecordButton"));
	portraitRecordButton->setCheckable(true);
	connect(portraitRecordButton.data(), &QPushButton::clicked, this, [this]() { ToggleCompanionRecording(); });
	layout->addWidget(portraitRecordButton);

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
	if (outputHandler && outputHandler->CompanionRecordingActive()) {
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
	if (outputHandler && !outputHandler->FinalizeCompanionRecordingStop(stoppingOutput, code, savedPath)) {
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

OBSSource OBSBasic::PortraitMirrorSource()
{
	OBSSource source = IsPreviewProgramMode() ? GetProgramSource() : GetCurrentSceneSource();
	if (!source) {
		source = GetCurrentSceneSource();
	}
	return source;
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

	OBSSource liveScene = PortraitMirrorSource();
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

	if (portraitMirrorItem) {
		CompanionBoundsLayout layout =
			CompanionItemBounds(ovi.base_width, ovi.base_height, portraitCanvasConfig.fitMode);
		struct vec2 pos = {0.0f, 0.0f};
		struct vec2 bounds = {layout.boundsX, layout.boundsY};
		obs_sceneitem_set_pos(portraitMirrorItem, &pos);
		obs_sceneitem_set_alignment(portraitMirrorItem, OBS_ALIGN_TOP | OBS_ALIGN_LEFT);
		obs_sceneitem_set_bounds_type(portraitMirrorItem,
					      layout.scaleOuter ? OBS_BOUNDS_SCALE_OUTER : OBS_BOUNDS_SCALE_INNER);
		obs_sceneitem_set_bounds_alignment(portraitMirrorItem, OBS_ALIGN_CENTER);
		obs_sceneitem_set_bounds(portraitMirrorItem, &bounds);
	}

	obs_canvas_set_channel(canvas, 0, obs_scene_get_source(portraitMirrorScene));
}

static QString FormatPortraitCanvasStatus(obs_canvas_t *canvas, CanvasOrientation orient, bool companionRecActive,
					  bool companionRecLinked)
{
	obs_video_info ovi = {};
	if (!canvas || !obs_canvas_get_video_info(canvas, &ovi) || ovi.base_width == 0 || ovi.base_height == 0) {
		return QTStr("Basic.PortraitCanvas.Inactive");
	}
	QString text =
		QString("%1: %2x%3").arg(QT_UTF8(CompanionCanvasName(orient))).arg(ovi.base_width).arg(ovi.base_height);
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

void OBSBasic::UpdatePortraitCanvasControls(bool deferred, bool effectiveEnabled, bool companionRecActive)
{
	if (portraitDeferredBanner) {
		if (deferred) {
			const QString pluginName =
				QT_UTF8(ConflictingVerticalPluginDisplayName(portraitDeferredPlugin));
			portraitDeferredBanner->setText(QTStr("Basic.PortraitCanvas.DeferredByPlugin").arg(pluginName));
			portraitDeferredBanner->show();
		} else {
			portraitDeferredBanner->hide();
		}
	}

	UpdateCompanionRecordButton(portraitRecordButton, effectiveEnabled, companionRecActive,
				    portraitCompanionOrientation);
	if (portraitEnableCheck) {
		QSignalBlocker block(portraitEnableCheck);
		portraitEnableCheck->setChecked(portraitCanvasConfig.enabled);
		portraitEnableCheck->setEnabled(!deferred && !companionRecActive);
	}
	if (portraitRecordWithStreamCheck) {
		QSignalBlocker block(portraitRecordWithStreamCheck);
		portraitRecordWithStreamCheck->setChecked(portraitCanvasConfig.recordWithMainStream);
		portraitRecordWithStreamCheck->setEnabled(effectiveEnabled);
	}
	if (portraitRecordWithRecordCheck) {
		QSignalBlocker block(portraitRecordWithRecordCheck);
		portraitRecordWithRecordCheck->setChecked(portraitCanvasConfig.recordWithMainRecord);
		portraitRecordWithRecordCheck->setEnabled(effectiveEnabled);
	}
	if (portraitFitCombo) {
		QSignalBlocker block(portraitFitCombo);
		int idx = portraitFitCombo->findData(static_cast<int>(portraitCanvasConfig.fitMode));
		if (idx >= 0) {
			portraitFitCombo->setCurrentIndex(idx);
		}
		portraitFitCombo->setEnabled(effectiveEnabled);
	}
}

void OBSBasic::UpdatePortraitCanvasDockUI()
{
	const bool deferred = IsPortraitCanvasDeferredByPlugin();
	const bool effectiveEnabled = IsCompanionCanvasEffectivelyEnabled(portraitCanvasConfig, deferred);
	const bool companionRecActive = !deferred && outputHandler && outputHandler->CompanionRecordingActive();
	const bool companionRecLinked = !deferred && outputHandler && outputHandler->CompanionRecordingLinked();

	UpdatePortraitCanvasControls(deferred, effectiveEnabled, companionRecActive);
	if (portraitInfoLabel) {
		if (deferred) {
			const QString pluginName =
				QT_UTF8(ConflictingVerticalPluginDisplayName(portraitDeferredPlugin));
			portraitInfoLabel->setText(QTStr("Basic.PortraitCanvas.DeferredStatus").arg(pluginName));
		} else {
			OBSCanvas canvas = GetPortraitCanvas();
			portraitInfoLabel->setText(FormatPortraitCanvasStatus(canvas, portraitCompanionOrientation,
									      companionRecActive, companionRecLinked));
		}
	}
	if (ui && ui->statusbar) {
		const QString label = portraitCompanionOrientation == CanvasOrientation::Landscape
					      ? QTStr("Basic.StatusBar.CompanionLandscape")
					      : QTStr("Basic.StatusBar.CompanionVertical");
		ui->statusbar->SetCompanionCanvasVisible(effectiveEnabled, label);
	}
}
