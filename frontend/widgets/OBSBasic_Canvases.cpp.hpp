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
		portraitSceneSignals.clear();
		portraitActiveSceneOwner = nullptr;
		{
			std::lock_guard<std::mutex> lock(portraitRenderMutex);
			portraitActiveScene = nullptr;
			portraitCanvas = nullptr;
		}
		if (portraitPreview) {
			portraitPreview->ResetInteractionState();
		}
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
	portraitSceneSignals.clear();
	portraitActiveSceneOwner = nullptr;
	{
		std::lock_guard<std::mutex> lock(portraitRenderMutex);
		portraitActiveScene = nullptr;
		portraitCanvas = nullptr;
	}
	if (portraitPreview) {
		portraitPreview->ResetInteractionState();
	}

	// Delete canvases one-by-one to ensure OBS_FRONTEND_EVENT_CANVAS_REMOVED is sent for each
	while (!canvases.empty()) {
		RemoveCanvas(OBSCanvas(canvases.back()));
	}
}

void OBSBasic::UpdatePortraitRenderFlags() noexcept
{
	const bool deferred = IsPortraitCanvasDeferredByPlugin();
	portraitRenderEnabled.store(IsCompanionCanvasEffectivelyEnabled(portraitCanvasConfig, deferred),
				    std::memory_order_release);
	portraitPreviewInteractive.store(ShouldEnableCompanionPreviewEditing(portraitCanvasConfig, deferred),
					 std::memory_order_release);
}

OBSCanvas OBSBasic::GetPortraitCanvas() const
{
	std::lock_guard<std::mutex> lock(portraitRenderMutex);
	return OBSGetStrongRef(portraitCanvas);
}

OBSScene OBSBasic::GetCurrentPortraitScene() const
{
	std::lock_guard<std::mutex> lock(portraitRenderMutex);
	OBSSource src = OBSGetStrongRef(portraitActiveScene);
	return src ? OBSScene(obs_scene_from_source(src)) : nullptr;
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
		cfg.compositionMode = CompanionCompositionModeFromSaved(
			static_cast<int>(config_get_int(activeConfiguration, "PortraitCanvas", "CompositionMode")));
		cfg.linkScenesToMain = config_get_bool(activeConfiguration, "PortraitCanvas", "LinkScenesToMain");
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
	config_set_int(activeConfiguration, "PortraitCanvas", "CompositionMode",
		       static_cast<int64_t>(portraitCanvasConfig.compositionMode));
	config_set_bool(activeConfiguration, "PortraitCanvas", "LinkScenesToMain",
			portraitCanvasConfig.linkScenesToMain);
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

static QPushButton *MakePortraitIconToolButton(QWidget *parent, const char *iconClass, const QString &fallbackText,
					       const QString &tip, const QString &objName)
{
	QPushButton *btn = new QPushButton(parent);
	btn->setObjectName(objName);
	btn->setToolTip(tip);
	btn->setAccessibleName(tip);
	btn->setFixedSize(26, 24);
	if (iconClass && *iconClass) {
		btn->setProperty("class", QStringLiteral("btn-tool ") + QString::fromLatin1(iconClass));
		return btn;
	}
	btn->setProperty("class", QStringLiteral("btn-tool"));
	btn->setText(fallbackText);
	btn->setStyleSheet(QStringLiteral("QPushButton { padding: 0px; min-width: 24px; }"));
	return btn;
}

static void SelectPortraitSceneByUuid(OBSBasic *main, const std::string &targetUuid)
{
	OBSCanvas canvas = main->GetPortraitCanvas();
	if (!canvas || targetUuid.empty()) {
		return;
	}
	if (OBSScene cur = main->GetCurrentPortraitScene()) {
		const char *curUuid = obs_source_get_uuid(obs_scene_get_source(cur));
		if (curUuid && targetUuid == curUuid) {
			return;
		}
	}
	struct LookupCtx {
		std::string uuid;
		OBSScene found;
	} ctx{targetUuid, nullptr};
	obs_canvas_enum_scenes(
		canvas,
		[](void *param, obs_source_t *src) {
			auto *c = static_cast<LookupCtx *>(param);
			const char *u = obs_source_get_uuid(src);
			if (u && c->uuid == u) {
				c->found = obs_scene_from_source(src);
				return false;
			}
			return true;
		},
		&ctx);
	if (ctx.found) {
		main->SetCurrentPortraitScene(ctx.found);
		main->SaveProject();
	}
}

static void ShowPortraitScenesContextMenu(OBSBasic *main, QListWidget *scenesList, const QPoint &pos)
{
	if (!scenesList) {
		return;
	}
	QMenu menu(main);
	menu.addAction(QTStr("Basic.PortraitCanvas.AddSceneTitle"), main, [main]() { main->AddPortraitScene(); });
	if (scenesList->currentItem()) {
		menu.addAction(QTStr("Rename"), main, [main]() { main->RenameSelectedPortraitScene(); });
		menu.addAction(QTStr("Basic.PortraitCanvas.LinkToMain") + QStringLiteral("..."), main,
			       [main, scenesList, pos]() {
				       main->ShowPortraitSceneLinkMenu(scenesList->mapToGlobal(pos));
			       });
		if (scenesList->count() > 1) {
			menu.addSeparator();
			menu.addAction(QTStr("Remove"), main, [main]() { main->RemoveSelectedPortraitScene(); });
		}
	}
	menu.exec(scenesList->mapToGlobal(pos));
}

static QHBoxLayout *BuildPortraitScenesHeader(OBSBasic *main, QWidget *parent, QPointer<QPushButton> &removeBtn,
					      QPointer<QPushButton> &linkBtn)
{
	QHBoxLayout *header = new QHBoxLayout();
	header->setContentsMargins(0, 0, 0, 0);
	header->setSpacing(4);
	header->addWidget(new QLabel(QTStr("Basic.PortraitCanvas.VerticalScenes"), parent), 1);

	QPushButton *addBtn = MakePortraitIconToolButton(parent, "icon-plus", QStringLiteral("+"),
							 QTStr("Basic.PortraitCanvas.AddSceneTitle"),
							 QStringLiteral("portraitAddSceneBtn"));
	QObject::connect(addBtn, &QPushButton::clicked, main, [main]() { main->AddPortraitScene(); });
	header->addWidget(addBtn);

	removeBtn = MakePortraitIconToolButton(parent, "icon-trash", QStringLiteral("−"), QTStr("Remove"),
					       QStringLiteral("portraitRemoveSceneBtn"));
	QObject::connect(removeBtn.data(), &QPushButton::clicked, main,
			 [main]() { main->RemoveSelectedPortraitScene(); });
	header->addWidget(removeBtn);

	linkBtn = MakePortraitIconToolButton(parent, nullptr, QStringLiteral("🔗"),
					     QTStr("Basic.PortraitCanvas.LinkTooltip"),
					     QStringLiteral("portraitLinkSceneBtn"));
	QObject::connect(linkBtn.data(), &QPushButton::clicked, main, [main, linkBtn]() {
		if (linkBtn) {
			main->ShowPortraitSceneLinkMenu(linkBtn->mapToGlobal(QPoint(0, linkBtn->height())));
		}
	});
	header->addWidget(linkBtn);

	QPushButton *upBtn = MakePortraitIconToolButton(parent, "icon-up", QStringLiteral("▲"), QTStr("MoveUp"),
							QStringLiteral("portraitSceneUpBtn"));
	QObject::connect(upBtn, &QPushButton::clicked, main, [main]() { main->MoveSelectedPortraitScene(-1); });
	header->addWidget(upBtn);

	QPushButton *downBtn = MakePortraitIconToolButton(parent, "icon-down", QStringLiteral("▼"), QTStr("MoveDown"),
							  QStringLiteral("portraitSceneDownBtn"));
	QObject::connect(downBtn, &QPushButton::clicked, main, [main]() { main->MoveSelectedPortraitScene(1); });
	header->addWidget(downBtn);
	return header;
}

static QHBoxLayout *BuildPortraitSourcesHeader(OBSBasic *main, QWidget *parent, QPointer<QPushButton> &removeBtn,
					       QPointer<QPushButton> &propsBtn)
{
	QHBoxLayout *header = new QHBoxLayout();
	header->setContentsMargins(0, 0, 0, 0);
	header->setSpacing(4);
	header->addWidget(new QLabel(QTStr("Basic.PortraitCanvas.VerticalSources"), parent), 1);

	QPushButton *addBtn = MakePortraitIconToolButton(parent, "icon-plus", QStringLiteral("+"), QTStr("Add"),
							 QStringLiteral("portraitAddSourceBtn"));
	QObject::connect(addBtn, &QPushButton::clicked, main, [main, addBtn]() {
		main->ShowAddPortraitSourceMenu(addBtn->mapToGlobal(QPoint(0, addBtn->height())));
	});
	header->addWidget(addBtn);

	removeBtn = MakePortraitIconToolButton(parent, "icon-trash", QStringLiteral("−"), QTStr("Remove"),
					       QStringLiteral("portraitRemoveSourceBtn"));
	QObject::connect(removeBtn.data(), &QPushButton::clicked, main,
			 [main]() { main->RemoveSelectedPortraitSource(); });
	header->addWidget(removeBtn);

	propsBtn = MakePortraitIconToolButton(parent, "icon-gear", QStringLiteral("⚙"), QTStr("Properties"),
					      QStringLiteral("portraitPropsSourceBtn"));
	QObject::connect(propsBtn.data(), &QPushButton::clicked, main,
			 [main]() { main->OpenSelectedPortraitSourceProperties(); });
	header->addWidget(propsBtn);

	QPushButton *upBtn = MakePortraitIconToolButton(parent, "icon-up", QStringLiteral("▲"), QTStr("MoveUp"),
							QStringLiteral("portraitSourceUpBtn"));
	QObject::connect(upBtn, &QPushButton::clicked, main,
			 [main]() { main->MoveSelectedPortraitSource(OBS_ORDER_MOVE_UP); });
	header->addWidget(upBtn);

	QPushButton *downBtn = MakePortraitIconToolButton(parent, "icon-down", QStringLiteral("▼"), QTStr("MoveDown"),
							  QStringLiteral("portraitSourceDownBtn"));
	QObject::connect(downBtn, &QPushButton::clicked, main,
			 [main]() { main->MoveSelectedPortraitSource(OBS_ORDER_MOVE_DOWN); });
	header->addWidget(downBtn);
	return header;
}

static void SetOptionalButtonEnabled(QPushButton *btn, bool enabled)
{
	if (btn) {
		btn->setEnabled(enabled);
	}
}

static void ConnectPortraitComboSelection(QComboBox *combo, OBSBasic *main, bool isModeCombo)
{
	QObject::connect(combo, QOverload<int>::of(&QComboBox::currentIndexChanged), main,
			 [main, combo, isModeCombo](int index) {
				 if (!combo || index < 0) {
					 return;
				 }
				 const int val = combo->itemData(index).toInt();
				 if (isModeCombo) {
					 main->SetPortraitCompositionMode(CompanionCompositionModeFromSaved(val));
				 } else {
					 main->SetPortraitFitMode(PortraitFitModeFromSaved(val));
				 }
			 });
}

static void ConnectPortraitScenesSignals(OBSBasic *main, QListWidget *scenesList)
{
	QObject::connect(scenesList, &QListWidget::currentItemChanged, main,
			 [main](QListWidgetItem *current, QListWidgetItem *) {
				 if (current) {
					 SelectPortraitSceneByUuid(main,
								   QT_TO_UTF8(current->data(Qt::UserRole).toString()));
				 }
			 });
	QObject::connect(scenesList, &QListWidget::customContextMenuRequested, main,
			 [main, scenesList](const QPoint &pos) {
				 ShowPortraitScenesContextMenu(main, scenesList, pos);
			 });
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

	portraitPreview = new OBSBasicPreview(container);
	portraitPreview->setObjectName(QStringLiteral("portraitPreview"));
	portraitPreview->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Expanding);
	portraitPreview->setMinimumSize(180, 120);
	portraitPreview->setMouseTracking(true);
	portraitPreview->setContextMenuPolicy(Qt::CustomContextMenu);
	portraitPreview->SetCanvasTarget(
		[this]() { return GetPortraitCanvas(); }, [this]() { return GetCurrentPortraitScene(); },
		[this]() { return portraitPreviewInteractive.load(std::memory_order_acquire); });
	connect(portraitPreview.data(), &OBSQTDisplay::DisplayCreated, this, [this](OBSQTDisplay *window) {
		if (portraitPreview) {
			portraitPreview->Init();
		}
		obs_display_add_draw_callback(window->GetDisplay(), OBSBasic::RenderPortraitPreview, this);
		obs_display_set_background_color(window->GetDisplay(), 0x181818);
	});
	connect(portraitPreview.data(), &QWidget::customContextMenuRequested, this, [this](const QPoint &pos) {
		if (portraitPreview &&
		    ShouldEnableCompanionPreviewEditing(portraitCanvasConfig, IsPortraitCanvasDeferredByPlugin())) {
			ShowPortraitSourceContextMenu(portraitPreview->mapToGlobal(pos));
		}
	});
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

	/* The settings below the buttons scroll when the dock is low (#7665). */
	QWidget *controls = new QWidget(container);
	QVBoxLayout *controlsLayout = new QVBoxLayout(controls);
	controlsLayout->setContentsMargins(0, 0, 0, 0);
	controlsLayout->setSpacing(6);

	portraitEnableCheck = new QCheckBox(QTStr("Basic.PortraitCanvas.Enable"), controls);
	connect(portraitEnableCheck.data(), &QCheckBox::toggled, this,
		[this](bool checked) { SetPortraitCanvasEnabled(checked); });
	controlsLayout->addWidget(portraitEnableCheck);

	portraitRecordWithStreamCheck = new QCheckBox(QTStr("Basic.PortraitCanvas.RecordWithMainStream"), controls);
	connect(portraitRecordWithStreamCheck.data(), &QCheckBox::toggled, this,
		[this](bool checked) { SetPortraitRecordWithMainStream(checked); });
	controlsLayout->addWidget(portraitRecordWithStreamCheck);

	portraitRecordWithRecordCheck = new QCheckBox(QTStr("Basic.PortraitCanvas.RecordWithMainRecord"), controls);
	connect(portraitRecordWithRecordCheck.data(), &QCheckBox::toggled, this,
		[this](bool checked) { SetPortraitRecordWithMainRecord(checked); });
	controlsLayout->addWidget(portraitRecordWithRecordCheck);

	QHBoxLayout *modeRow = new QHBoxLayout();
	modeRow->setContentsMargins(0, 0, 0, 0);
	modeRow->addWidget(new QLabel(QTStr("Basic.PortraitCanvas.Mode"), controls));
	portraitModeCombo = new QComboBox(controls);
	portraitModeCombo->setObjectName(QStringLiteral("portraitModeCombo"));
	portraitModeCombo->addItem(QTStr("Basic.PortraitCanvas.ModeMirror"),
				   static_cast<int>(CompanionCompositionMode::Mirror));
	portraitModeCombo->addItem(QTStr("Basic.PortraitCanvas.ModeIndependent"),
				   static_cast<int>(CompanionCompositionMode::IndependentScenes));
	ConnectPortraitComboSelection(portraitModeCombo, this, true);
	modeRow->addWidget(portraitModeCombo, 1);
	controlsLayout->addLayout(modeRow);

	portraitMirrorControls = new QWidget(controls);
	QHBoxLayout *fitRow = new QHBoxLayout(portraitMirrorControls);
	fitRow->setContentsMargins(0, 0, 0, 0);
	fitRow->addWidget(new QLabel(QTStr("Basic.PortraitCanvas.Scaling"), portraitMirrorControls));
	portraitFitCombo = new QComboBox(portraitMirrorControls);
	portraitFitCombo->addItem(QTStr("Basic.PortraitCanvas.ScaleFill"), static_cast<int>(PortraitFitMode::Fill));
	portraitFitCombo->addItem(QTStr("Basic.PortraitCanvas.ScaleFit"), static_cast<int>(PortraitFitMode::Fit));
	ConnectPortraitComboSelection(portraitFitCombo, this, false);
	fitRow->addWidget(portraitFitCombo, 1);
	controlsLayout->addWidget(portraitMirrorControls);

	portraitIndependentWorkspace = new QWidget(controls);
	portraitIndependentWorkspace->setObjectName(QStringLiteral("portraitIndependentWorkspace"));
	QVBoxLayout *wsLayout = new QVBoxLayout(portraitIndependentWorkspace);
	wsLayout->setContentsMargins(0, 2, 0, 0);
	wsLayout->setSpacing(6);

	portraitLinkScenesCheck =
		new QCheckBox(QTStr("Basic.PortraitCanvas.LinkScenesToMain"), portraitIndependentWorkspace);
	portraitLinkScenesCheck->setObjectName(QStringLiteral("portraitLinkScenesCheck"));
	connect(portraitLinkScenesCheck.data(), &QCheckBox::toggled, this,
		[this](bool checked) { SetPortraitLinkScenesToMain(checked); });
	wsLayout->addWidget(portraitLinkScenesCheck);

	wsLayout->addLayout(BuildPortraitScenesHeader(this, portraitIndependentWorkspace, portraitRemoveSceneBtn,
						      portraitLinkSceneBtn));

	portraitScenesList = new QListWidget(portraitIndependentWorkspace);
	portraitScenesList->setObjectName(QStringLiteral("portraitScenesList"));
	portraitScenesList->setMinimumHeight(88);
	portraitScenesList->setMaximumHeight(130);
	portraitScenesList->setContextMenuPolicy(Qt::CustomContextMenu);
	wsLayout->addWidget(portraitScenesList);

	wsLayout->addLayout(BuildPortraitSourcesHeader(this, portraitIndependentWorkspace, portraitRemoveSourceBtn,
						       portraitPropsSourceBtn));

	portraitSourcesTree = new SourceTree(portraitIndependentWorkspace);
	portraitSourcesTree->setObjectName(QStringLiteral("portraitSourcesTree"));
	portraitSourcesTree->setMinimumHeight(96);
	portraitSourcesTree->setMaximumHeight(160);
	portraitSourcesTree->setSelectionMode(QAbstractItemView::ExtendedSelection);
	portraitSourcesTree->setDragEnabled(true);
	portraitSourcesTree->setAcceptDrops(true);
	portraitSourcesTree->setDropIndicatorShown(true);
	portraitSourcesTree->setDragDropMode(QAbstractItemView::InternalMove);
	portraitSourcesTree->setContextMenuPolicy(Qt::CustomContextMenu);
	portraitSourcesTree->SetSceneProvider([this]() { return GetCurrentPortraitScene(); });
	portraitSourcesTree->SetPreview(portraitPreview.data());
	if (portraitSourcesTree->selectionModel()) {
		connect(portraitSourcesTree->selectionModel(), &QItemSelectionModel::selectionChanged, this,
			[this](const QItemSelection &, const QItemSelection &) { UpdatePortraitSourceToolbarState(); });
	}
	connect(portraitSourcesTree.data(), &QWidget::customContextMenuRequested, this, [this](const QPoint &pos) {
		if (portraitSourcesTree) {
			ShowPortraitSourceContextMenu(portraitSourcesTree->mapToGlobal(pos));
		}
	});
	wsLayout->addWidget(portraitSourcesTree);

	ConnectPortraitScenesSignals(this, portraitScenesList);

	portraitIndependentWorkspace->hide();
	controlsLayout->addWidget(portraitIndependentWorkspace);

	layout->addWidget(new ShrinkableControls(controls, container));

	portraitCanvasDock->setWidget(container);
	HideWithDock(portraitCanvasDock, portraitPreview);
	SyncPortraitCanvasFromProfile();
}

void OBSBasic::RenderPortraitPreview(void *data, uint32_t cx, uint32_t cy)
{
	OBSBasic *window = static_cast<OBSBasic *>(data);
	if (!window->portraitRenderEnabled.load(std::memory_order_acquire)) {
		return;
	}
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

	const bool interactive = window->portraitPreviewInteractive.load(std::memory_order_acquire);
	if (window->portraitPreview) {
		window->portraitPreview->SetViewportMetrics(x, y, newCX, newCY, scale);
	}

	const float right = static_cast<float>(cx) - static_cast<float>(x);
	const float bottom = static_cast<float>(cy) - static_cast<float>(y);

	gs_viewport_push();
	gs_projection_push();

	if (interactive && window->portraitPreview) {
		gs_ortho(-static_cast<float>(x), right, -static_cast<float>(y), bottom, -100.0f, 100.0f);
		window->portraitPreview->DrawOverflow();
	}

	gs_ortho(0.0f, static_cast<float>(ovi.base_width), 0.0f, static_cast<float>(ovi.base_height), -100.0f, 100.0f);
	gs_set_viewport(x, y, newCX, newCY);
	obs_render_canvas_texture_src_color_only(canvas);
	gs_load_vertexbuffer(nullptr);

	if (interactive && window->portraitPreview) {
		gs_ortho(-static_cast<float>(x), right, -static_cast<float>(y), bottom, -100.0f, 100.0f);
		gs_reset_viewport();
		window->portraitPreview->DrawSceneEditing();
		window->portraitPreview->DrawSnapGuides();
	}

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

static OBSCanvas FindExistingCompanionCanvas(const std::vector<OBS::Canvas> &canvases, const std::string &preferredUuid)
{
	if (!preferredUuid.empty()) {
		for (const auto &existing : canvases) {
			const char *u = obs_canvas_get_uuid(existing);
			if (u && preferredUuid == u) {
				return OBSCanvas(existing);
			}
		}
	}
	for (const auto &existing : canvases) {
		const char *name = obs_canvas_get_name(existing);
		if (name && (strcmp(name, "Portrait") == 0 || strcmp(name, "Landscape") == 0)) {
			return OBSCanvas(existing);
		}
	}
	return nullptr;
}

static std::size_t CountCanvasScenes(obs_canvas_t *canvas)
{
	if (!canvas) {
		return 0;
	}
	std::size_t count = 0;
	obs_canvas_enum_scenes(
		canvas,
		[](void *param, obs_source_t *) {
			++(*static_cast<std::size_t *>(param));
			return true;
		},
		&count);
	return count;
}

static bool IsCompanionOutputActive(BasicOutputHandler *outputHandler)
{
	return outputHandler &&
	       (outputHandler->CompanionRecordingActive() || outputHandler->CompanionStreamingActive());
}

static bool EnsurePortraitCanvasVideoReady(OBSBasic *main, OBSCanvas &canvas, const char *targetName,
					   obs_video_info &companionOvi)
{
	if (!canvas) {
		const OBS::Canvas &added = main->AddCanvas(targetName, &companionOvi, ACTIVATE | SCENE_REF);
		canvas = OBSCanvas(added);
		return canvas != nullptr;
	}
	obs_canvas_set_name(canvas, targetName);
	return obs_canvas_reset_video(canvas, &companionOvi) || obs_canvas_has_video(canvas);
}

static void ResetPortraitCanvasOnDisable(OBSBasic *main, OBSCanvas &existing, OBSBasicPreview *preview,
					 std::mutex &renderMutex, OBSWeakSource &activeScene,
					 OBSWeakCanvas &portraitCanvas, bool retainWeakWhenPreserved)
{
	if (preview) {
		preview->ResetInteractionState();
	}
	if (existing && CountCanvasScenes(existing) > 0) {
		/* Preserve saved vertical scenes when disabling (#7471). */
		if (retainWeakWhenPreserved) {
			std::lock_guard<std::mutex> lock(renderMutex);
			portraitCanvas = OBSGetWeakRef(existing);
		}
		obs_canvas_set_channel(existing, 0, nullptr);
		return;
	}
	{
		std::lock_guard<std::mutex> lock(renderMutex);
		activeScene = nullptr;
		portraitCanvas = nullptr;
	}
	if (existing) {
		main->RemoveCanvas(existing);
	}
}

void OBSBasic::SetPortraitCanvasEnabled(bool enabled)
{
	if (!portraitPluginDetectionDone || IsPortraitCanvasDeferredByPlugin() ||
	    IsCompanionOutputActive(outputHandler.get())) {
		UpdatePortraitCanvasDockUI();
		return;
	}

	const bool enabledChanged = (portraitCanvasConfig.enabled != enabled);
	portraitCanvasConfig.enabled = enabled;
	UpdatePortraitRenderFlags();
	if (enabledChanged) {
		SavePortraitCanvasConfig();
	}

	if (!enabled) {
		OBSCanvas existing = GetPortraitCanvas();
		ClearPortraitCanvasMirror();
		portraitSceneSignals.clear();
		portraitActiveSceneOwner = nullptr;
		ResetPortraitCanvasOnDisable(this, existing, portraitPreview, portraitRenderMutex, portraitActiveScene,
					     portraitCanvas, false);
		UpdatePortraitCanvasDockUI();
		return;
	}

	obs_video_info companionOvi = {};
	if (!BuildCompanionVideoInfo(portraitCanvasConfig, companionOvi, portraitCompanionOrientation)) {
		UpdatePortraitCanvasDockUI();
		return;
	}

	OBSCanvas canvas = GetPortraitCanvas();
	if (!canvas) {
		canvas = FindExistingCompanionCanvas(canvases, portraitSavedCanvasUuid);
	}
	const char *targetName = CompanionCanvasName(portraitCompanionOrientation);
	if (!EnsurePortraitCanvasVideoReady(this, canvas, targetName, companionOvi)) {
		blog(LOG_WARNING, "Companion canvas video reset failed while video is active; leaving disabled");
		portraitCanvasConfig.enabled = false;
		UpdatePortraitRenderFlags();
		if (enabledChanged) {
			SavePortraitCanvasConfig();
		}
		ShowStatusBarMessage(QTStr("Basic.PortraitCanvas.VideoResetBusy"));
		UpdatePortraitCanvasDockUI();
		return;
	}

	{
		std::lock_guard<std::mutex> lock(portraitRenderMutex);
		portraitCanvas = OBSGetWeakRef(canvas);
	}
	if (const char *u = obs_canvas_get_uuid(canvas); u && *u) {
		portraitSavedCanvasUuid = u;
	}
	if (portraitCanvasConfig.compositionMode == CompanionCompositionMode::IndependentScenes) {
		ClearPortraitCanvasMirror();
		EnsurePortraitIndependentScene();
		if (portraitCanvasConfig.linkScenesToMain) {
			OnMainSceneChangedForPortraitCanvas();
		}
	} else {
		UpdatePortraitCanvasSource();
	}
	RefreshPortraitScenesList();
	RefreshPortraitSourcesList();
	UpdatePortraitCanvasDockUI();
}

void OBSBasic::SetPortraitCompositionMode(CompanionCompositionMode mode)
{
	if (IsPortraitCanvasDeferredByPlugin() || portraitCanvasConfig.compositionMode == mode) {
		UpdatePortraitCanvasDockUI();
		return;
	}
	portraitCanvasConfig.compositionMode = mode;
	UpdatePortraitRenderFlags();
	SavePortraitCanvasConfig();
	if (portraitPreview) {
		portraitPreview->ResetInteractionState();
	}

	if (portraitCanvasConfig.enabled) {
		if (mode == CompanionCompositionMode::IndependentScenes) {
			ClearPortraitCanvasMirror();
			EnsurePortraitIndependentScene();
		} else {
			portraitSceneSignals.clear();
			UpdatePortraitCanvasSource();
		}
	}
	RefreshPortraitScenesList();
	RefreshPortraitSourcesList();
	UpdatePortraitCanvasDockUI();
	SaveProject();
}

void OBSBasic::SetPortraitLinkScenesToMain(bool enabled)
{
	if (IsPortraitCanvasDeferredByPlugin() || portraitCanvasConfig.linkScenesToMain == enabled) {
		UpdatePortraitCanvasDockUI();
		return;
	}
	portraitCanvasConfig.linkScenesToMain = enabled;
	SavePortraitCanvasConfig();
	if (enabled) {
		OnMainSceneChangedForPortraitCanvas();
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
	QComboBox *modeCombo = nullptr;
	QCheckBox *recWithStreamCheck = nullptr;
	QCheckBox *recWithRecCheck = nullptr;
	QCheckBox *streamWithStreamCheck = nullptr;
	QCheckBox *linkScenesCheck = nullptr;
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

	w.modeCombo = new QComboBox(group);
	w.modeCombo->addItem(QTStr("Basic.PortraitCanvas.ModeMirror"),
			     static_cast<int>(CompanionCompositionMode::Mirror));
	w.modeCombo->addItem(QTStr("Basic.PortraitCanvas.ModeIndependent"),
			     static_cast<int>(CompanionCompositionMode::IndependentScenes));
	w.modeCombo->setCurrentIndex(w.modeCombo->findData(static_cast<int>(cfg.compositionMode)));
	form->addRow(QTStr("Basic.PortraitCanvas.Mode"), w.modeCombo);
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

	w.linkScenesCheck = new QCheckBox(QTStr("Basic.PortraitCanvas.LinkScenesToMain"), group);
	w.linkScenesCheck->setChecked(cfg.linkScenesToMain);
	layout->addWidget(w.linkScenesCheck);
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
	cfg.compositionMode = CompanionCompositionModeFromSaved(w.modeCombo->currentData().toInt());
	cfg.linkScenesToMain = w.linkScenesCheck->isChecked();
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

static bool ValidatePortraitSettingsRecPath(QDialog *dlg, QLineEdit *recPathEdit)
{
	const QString customPath = recPathEdit->text().trimmed();
	if (!customPath.isEmpty() && !QDir(customPath).exists()) {
		OBSMessageBox::warning(dlg, QTStr("Basic.PortraitCanvas.SettingsTitle"),
				       QTStr("Basic.PortraitCanvas.RecordPathInvalid"));
		return false;
	}
	return true;
}

static QDialogButtonBox *BuildPortraitSettingsButtonBox(QDialog *dlg, QLineEdit *recPathEdit)
{
	auto *buttons = new QDialogButtonBox(QDialogButtonBox::Ok | QDialogButtonBox::Cancel, dlg);
	QObject::connect(buttons, &QDialogButtonBox::accepted, dlg, [dlg, recPathEdit]() {
		if (ValidatePortraitSettingsRecPath(dlg, recPathEdit)) {
			dlg->accept();
		}
	});
	QObject::connect(buttons, &QDialogButtonBox::rejected, dlg, &QDialog::reject);
	return buttons;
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
	root->addWidget(BuildPortraitSettingsButtonBox(&dlg, w.recPathEdit));

	if (dlg.exec() != QDialog::Accepted) {
		return;
	}

	if (IsPortraitCanvasDeferredByPlugin()) {
		UpdatePortraitCanvasDockUI();
		return;
	}

	const CompanionCompositionMode prevMode = portraitCanvasConfig.compositionMode;
	const bool canApplyResolution = !videoBusyAtOpen && !IsCompanionVideoBusy(outputHandler.get());
	const bool syncVideo = ApplyPortraitSettingsFromWidgets(w, canApplyResolution, portraitCanvasConfig);
	const CompanionCompositionMode newMode = portraitCanvasConfig.compositionMode;
	SavePortraitCanvasConfig();
	if (syncVideo) {
		SyncPortraitCanvasVideo();
	}
	const bool modeChanged = (prevMode != newMode);
	if (portraitCanvasConfig.enabled && newMode == CompanionCompositionMode::IndependentScenes) {
		if (modeChanged) {
			ClearPortraitCanvasMirror();
		}
		EnsurePortraitIndependentScene();
		if (portraitCanvasConfig.linkScenesToMain) {
			OnMainSceneChangedForPortraitCanvas();
		}
	} else if (portraitCanvasConfig.enabled) {
		portraitSceneSignals.clear();
		portraitActiveSceneOwner = nullptr;
		UpdatePortraitCanvasSource();
	}
	RefreshPortraitScenesList();
	RefreshPortraitSourcesList();
	UpdatePortraitCanvasDockUI();
	if (modeChanged) {
		SaveProject();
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

void OBSBasic::StartCompanionStreamingFromHotkey()
{
	QMetaObject::invokeMethod(
		this,
		[this]() {
			if (outputHandler && !outputHandler->CompanionStreamingActive()) {
				ToggleCompanionStreaming();
			}
		},
		Qt::QueuedConnection);
}

void OBSBasic::StopCompanionStreamingFromHotkey()
{
	QMetaObject::invokeMethod(
		this,
		[this]() {
			if (outputHandler && outputHandler->CompanionStreamingActive()) {
				ToggleCompanionStreaming();
			}
		},
		Qt::QueuedConnection);
}

void OBSBasic::StartCompanionRecordingFromHotkey()
{
	QMetaObject::invokeMethod(
		this,
		[this]() {
			if (outputHandler && !outputHandler->CompanionRecordingActive()) {
				ToggleCompanionRecording();
			}
		},
		Qt::QueuedConnection);
}

void OBSBasic::StopCompanionRecordingFromHotkey()
{
	QMetaObject::invokeMethod(
		this,
		[this]() {
			if (outputHandler && outputHandler->CompanionRecordingActive()) {
				ToggleCompanionRecording();
			}
		},
		Qt::QueuedConnection);
}

void OBSBasic::OnCompanionStreamingStarted(obs_output_t *output, bool linked)
{
	UpdatePortraitRenderFlags();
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
	UpdatePortraitRenderFlags();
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

	UpdatePortraitRenderFlags();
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
	UpdatePortraitRenderFlags();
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

	UpdatePortraitRenderFlags();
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
	UpdatePortraitRenderFlags();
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
	UpdatePortraitRenderFlags();
	if (!portraitPluginDetectionDone || IsPortraitCanvasDeferredByPlugin()) {
		/* Non-destructive deferral (#7475): before plugins finish loading or
		 * when a conflicting vertical plugin is active, keep saved profile
		 * config and any loaded companion canvas scenes intact without
		 * allocating a video mix. */
		ClearPortraitCanvasMirror();
		portraitSceneSignals.clear();
		portraitActiveSceneOwner = nullptr;
		{
			std::lock_guard<std::mutex> lock(portraitRenderMutex);
			portraitCanvas = nullptr;
		}
		if (portraitPreview) {
			portraitPreview->ResetInteractionState();
		}
		UpdatePortraitCanvasDockUI();
		return;
	}
	if (portraitCanvasConfig.enabled) {
		SetPortraitCanvasEnabled(true);
		return;
	}
	OBSCanvas existing = GetPortraitCanvas();
	if (!existing) {
		existing = FindExistingCompanionCanvas(canvases, portraitSavedCanvasUuid);
	}
	ClearPortraitCanvasMirror();
	portraitSceneSignals.clear();
	portraitActiveSceneOwner = nullptr;
	ResetPortraitCanvasOnDisable(this, existing, portraitPreview, portraitRenderMutex, portraitActiveScene,
				     portraitCanvas, true);
	RefreshPortraitScenesList();
	RefreshPortraitSourcesList();
	UpdatePortraitCanvasDockUI();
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
	if (portraitCanvasConfig.compositionMode == CompanionCompositionMode::IndependentScenes) {
		EnsurePortraitIndependentScene();
	} else {
		UpdatePortraitCanvasSource();
	}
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
	if (!portraitPluginDetectionDone || IsPortraitCanvasDeferredByPlugin() || !portraitCanvasConfig.enabled) {
		return;
	}
	if (portraitCanvasConfig.compositionMode == CompanionCompositionMode::IndependentScenes) {
		EnsurePortraitIndependentScene();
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

static void SetPortraitComboData(QComboBox *combo, int value, bool enabled)
{
	if (!combo) {
		return;
	}
	QSignalBlocker block(combo);
	const int idx = combo->findData(value);
	if (idx >= 0) {
		combo->setCurrentIndex(idx);
	}
	combo->setEnabled(enabled);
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
	SetPortraitComboData(portraitFitCombo, static_cast<int>(portraitCanvasConfig.fitMode), effectiveEnabled);
	SetPortraitComboData(portraitModeCombo, static_cast<int>(portraitCanvasConfig.compositionMode),
			     effectiveEnabled);

	const bool showIndependent = effectiveEnabled && portraitCanvasConfig.compositionMode ==
								 CompanionCompositionMode::IndependentScenes;
	if (portraitMirrorControls) {
		portraitMirrorControls->setVisible(!showIndependent);
	}
	if (portraitIndependentWorkspace) {
		portraitIndependentWorkspace->setVisible(showIndependent);
	}
	SetPortraitCheckBoxState(portraitLinkScenesCheck, portraitCanvasConfig.linkScenesToMain, showIndependent);
	OBSCanvas canvas = portraitCanvasConfig.enabled ? GetPortraitCanvas() : OBSCanvas{};
	UpdatePortraitInfoLabelUI(portraitInfoLabel, deferred, portraitDeferredPlugin, canvas,
				  portraitCompanionOrientation, companionRecActive, companionRecLinked,
				  companionStreamActive, companionStreamLinked);
	UpdatePortraitRenderFlags();
	if (ui && ui->statusbar) {
		const QString label = portraitCompanionOrientation == CanvasOrientation::Landscape
					      ? QTStr("Basic.StatusBar.CompanionLandscape")
					      : QTStr("Basic.StatusBar.CompanionVertical");
		ui->statusbar->SetCompanionCanvasVisible(effectiveEnabled, label);
	}
}

/* ------------------------------------------------------------------------- */
/* Independent Vertical Canvas Scenes, Sources & Main Scene Linking (#7471)  */

static std::vector<OBSScene> CollectCanvasScenes(obs_canvas_t *canvas)
{
	std::vector<OBSScene> scenes;
	if (!canvas) {
		return scenes;
	}
	obs_canvas_enum_scenes(
		canvas,
		[](void *param, obs_source_t *src) {
			auto *out = static_cast<std::vector<OBSScene> *>(param);
			if (obs_scene_t *s = obs_scene_from_source(src)) {
				out->emplace_back(s);
			}
			return true;
		},
		&scenes);
	return scenes;
}

static OBSScene FindCanvasSceneByUuid(obs_canvas_t *canvas, const std::string &uuid)
{
	if (!canvas || uuid.empty()) {
		return nullptr;
	}
	for (const OBSScene &s : CollectCanvasScenes(canvas)) {
		const char *u = obs_source_get_uuid(obs_scene_get_source(s));
		if (u && uuid == u) {
			return s;
		}
	}
	return nullptr;
}

void OBSBasic::PortraitSceneItemsChanged(void *data, calldata_t *)
{
	OBSBasic *self = static_cast<OBSBasic *>(data);
	if (self->portraitSourcesTree && self->portraitSourcesTree->IgnoreReorder()) {
		return;
	}
	QMetaObject::invokeMethod(self, &OBSBasic::RefreshPortraitSourcesList, Qt::QueuedConnection);
}

static void PortraitActiveSceneRemoved(void *data, calldata_t *params)
{
	obs_source_t *removed = static_cast<obs_source_t *>(calldata_ptr(params, "source"));
	OBSWeakSource weakRemoved = removed ? OBSGetWeakRef(removed) : OBSWeakSource{};
	QMetaObject::invokeMethod(
		static_cast<OBSBasic *>(data),
		[self = static_cast<OBSBasic *>(data), weakRemoved]() {
			OBSSource strongRemoved = OBSGetStrongRef(weakRemoved);
			OBSScene cur = self->GetCurrentPortraitScene();
			if (!cur || (strongRemoved && obs_scene_get_source(cur) == strongRemoved)) {
				self->SetCurrentPortraitScene(nullptr);
			}
		},
		Qt::QueuedConnection);
}

void OBSBasic::SetCurrentPortraitScene(obs_scene_t *scene)
{
	portraitSceneSignals.clear();
	portraitActiveSceneOwner = nullptr;
	if (portraitPreview) {
		portraitPreview->ResetInteractionState();
	}
	if (!scene) {
		{
			std::lock_guard<std::mutex> lock(portraitRenderMutex);
			portraitActiveScene = nullptr;
		}
		portraitActiveSceneUuid.clear();
		RefreshPortraitScenesList();
		RefreshPortraitSourcesList();
		return;
	}

	obs_source_t *src = obs_scene_get_source(scene);
	{
		std::lock_guard<std::mutex> lock(portraitRenderMutex);
		portraitActiveScene = src ? OBSGetWeakRef(src) : OBSWeakSource{};
	}
	portraitActiveSceneOwner = src ? OBSSource(src) : nullptr;
	const char *uuid = src ? obs_source_get_uuid(src) : nullptr;
	portraitActiveSceneUuid = (uuid && *uuid) ? std::string(uuid) : std::string();

	if (signal_handler_t *sh = src ? obs_source_get_signal_handler(src) : nullptr) {
		portraitSceneSignals.emplace_back(sh, "remove", PortraitActiveSceneRemoved, this);
		portraitSceneSignals.emplace_back(sh, "item_add", OBSBasic::PortraitSceneItemsChanged, this);
		portraitSceneSignals.emplace_back(sh, "item_remove", OBSBasic::PortraitSceneItemsChanged, this);
		portraitSceneSignals.emplace_back(sh, "reorder", OBSBasic::PortraitSceneItemsChanged, this);
	}

	if (portraitCanvasConfig.enabled && !IsPortraitCanvasDeferredByPlugin() &&
	    portraitCanvasConfig.compositionMode == CompanionCompositionMode::IndependentScenes) {
		if (OBSCanvas canvas = GetPortraitCanvas()) {
			obs_canvas_set_channel(canvas, 0, src);
		}
	}

	RefreshPortraitScenesList();
	RefreshPortraitSourcesList();
}

static OBSScene PickOrderedPortraitScene(obs_canvas_t *canvas, const std::vector<OBSScene> &scenes,
					 const std::vector<std::string> &savedOrder)
{
	std::vector<std::string> liveUuids;
	liveUuids.reserve(scenes.size());
	for (const OBSScene &s : scenes) {
		const char *u = obs_source_get_uuid(obs_scene_get_source(s));
		if (u && *u) {
			liveUuids.emplace_back(u);
		}
	}
	const std::vector<std::string> ordered = OrderCompanionSceneUuids(savedOrder, liveUuids);
	if (!ordered.empty()) {
		if (OBSScene found = FindCanvasSceneByUuid(canvas, ordered.front())) {
			return found;
		}
	}
	return scenes.front();
}

void OBSBasic::EnsurePortraitIndependentScene()
{
	if (!portraitPluginDetectionDone || IsPortraitCanvasDeferredByPlugin() || !portraitCanvasConfig.enabled ||
	    portraitCanvasConfig.compositionMode != CompanionCompositionMode::IndependentScenes) {
		return;
	}

	OBSCanvas canvas = GetPortraitCanvas();
	if (!canvas) {
		return;
	}

	std::vector<OBSScene> scenes = CollectCanvasScenes(canvas);
	if (scenes.empty()) {
		if (OBSSceneAutoRelease created = obs_canvas_scene_create(canvas, "Vertical Scene")) {
			scenes.emplace_back(created.Get());
		}
	}
	if (scenes.empty()) {
		return;
	}

	OBSScene active = GetCurrentPortraitScene();
	if (!active && !portraitActiveSceneUuid.empty()) {
		active = FindCanvasSceneByUuid(canvas, portraitActiveSceneUuid);
	}
	if (!active) {
		active = PickOrderedPortraitScene(canvas, scenes, portraitSceneOrder);
	}
	SetCurrentPortraitScene(active);
}

void OBSBasic::OnMainSceneChangedForPortraitCanvas()
{
	if (!portraitPluginDetectionDone || IsPortraitCanvasDeferredByPlugin() || !portraitCanvasConfig.enabled) {
		return;
	}
	if (portraitCanvasConfig.compositionMode == CompanionCompositionMode::Mirror) {
		UpdatePortraitCanvasSource();
		return;
	}

	OBSSource liveMain = IsPreviewProgramMode() ? GetProgramSource() : GetCurrentSceneSource();
	if (!liveMain) {
		liveMain = GetCurrentSceneSource();
	}
	if (!liveMain) {
		return;
	}
	const char *mainUuid = obs_source_get_uuid(liveMain);
	if (!mainUuid || !*mainUuid) {
		return;
	}

	const std::string targetVertUuid = ResolveLinkedVerticalSceneOnMainSwitch(
		portraitCanvasConfig, portraitSceneLinks, mainUuid, portraitActiveSceneUuid);
	if (targetVertUuid.empty()) {
		return;
	}

	OBSCanvas canvas = GetPortraitCanvas();
	if (!canvas) {
		return;
	}
	if (OBSScene targetScene = FindCanvasSceneByUuid(canvas, targetVertUuid)) {
		SetCurrentPortraitScene(targetScene);
		SaveProject();
	}
}

void OBSBasic::OnMainSceneListChangedForPortraitCanvas()
{
	std::unordered_set<std::string> validMainUuids;
	obs_enum_scenes(
		[](void *param, obs_source_t *src) {
			const char *u = obs_source_get_uuid(src);
			if (u && *u) {
				static_cast<std::unordered_set<std::string> *>(param)->insert(u);
			}
			return true;
		},
		&validMainUuids);

	std::unordered_set<std::string> validVertUuids;
	if (OBSCanvas canvas = GetPortraitCanvas()) {
		for (const OBSScene &s : CollectCanvasScenes(canvas)) {
			const char *u = obs_source_get_uuid(obs_scene_get_source(s));
			if (u && *u) {
				validVertUuids.insert(u);
			}
		}
	}

	if (!validVertUuids.empty() && portraitSceneLinks.PruneMissing(validMainUuids, validVertUuids) > 0) {
		SaveProject();
	}
	RefreshPortraitScenesList();
}

void OBSBasic::SavePortraitCanvasCollectionData(obs_data_t *saveData) const
{
	if (!saveData) {
		return;
	}
	OBSCanvas canvas = GetPortraitCanvas();
	const std::string canvasUuid = (canvas && obs_canvas_get_uuid(canvas))
					       ? std::string(obs_canvas_get_uuid(canvas))
					       : portraitSavedCanvasUuid;

	if (canvasUuid.empty() && portraitActiveSceneUuid.empty() && portraitSceneOrder.empty() &&
	    portraitSceneLinks.Empty()) {
		return;
	}

	OBSDataAutoRelease obj = obs_data_create();
	if (!canvasUuid.empty()) {
		obs_data_set_string(obj, "canvas_uuid", canvasUuid.c_str());
	}
	if (!portraitActiveSceneUuid.empty()) {
		obs_data_set_string(obj, "active_scene_uuid", portraitActiveSceneUuid.c_str());
	}

	OBSDataArrayAutoRelease orderArr = obs_data_array_create();
	for (const std::string &u : portraitSceneOrder) {
		OBSDataAutoRelease item = obs_data_create();
		obs_data_set_string(item, "uuid", u.c_str());
		obs_data_array_push_back(orderArr, item);
	}
	obs_data_set_array(obj, "scene_order", orderArr);

	OBSDataArrayAutoRelease linksArr = obs_data_array_create();
	for (const auto &kv : portraitSceneLinks.Entries()) {
		OBSDataAutoRelease item = obs_data_create();
		obs_data_set_string(item, "main_uuid", kv.first.c_str());
		obs_data_set_string(item, "vertical_uuid", kv.second.c_str());
		obs_data_array_push_back(linksArr, item);
	}
	obs_data_set_array(obj, "scene_links", linksArr);

	obs_data_set_obj(saveData, "companion_canvas", obj);
}

static void LoadPortraitSceneOrderArray(obs_data_t *obj, std::vector<std::string> &orderOut)
{
	OBSDataArrayAutoRelease orderArr = obs_data_get_array(obj, "scene_order");
	if (!orderArr) {
		return;
	}
	const size_t count = obs_data_array_count(orderArr);
	for (size_t i = 0; i < count; ++i) {
		OBSDataAutoRelease item = obs_data_array_item(orderArr, i);
		const char *u = obs_data_get_string(item, "uuid");
		if (u && *u) {
			orderOut.emplace_back(u);
		}
	}
}

static void LoadPortraitSceneLinksArray(obs_data_t *obj, CompanionSceneLinkMap &linksOut)
{
	OBSDataArrayAutoRelease linksArr = obs_data_get_array(obj, "scene_links");
	if (!linksArr) {
		return;
	}
	const size_t count = obs_data_array_count(linksArr);
	for (size_t i = 0; i < count; ++i) {
		OBSDataAutoRelease item = obs_data_array_item(linksArr, i);
		const char *mu = obs_data_get_string(item, "main_uuid");
		const char *vu = obs_data_get_string(item, "vertical_uuid");
		if (mu && *mu && vu && *vu) {
			linksOut.SetLink(mu, vu);
		}
	}
}

void OBSBasic::LoadPortraitCanvasCollectionData(obs_data_t *collectionData)
{
	ClearPortraitCanvasCollectionData();
	if (!collectionData) {
		return;
	}
	OBSDataAutoRelease obj = obs_data_get_obj(collectionData, "companion_canvas");
	if (!obj) {
		return;
	}

	if (const char *cu = obs_data_get_string(obj, "canvas_uuid"); cu && *cu) {
		portraitSavedCanvasUuid = cu;
	}
	if (const char *au = obs_data_get_string(obj, "active_scene_uuid"); au && *au) {
		portraitActiveSceneUuid = au;
	}

	LoadPortraitSceneOrderArray(obj, portraitSceneOrder);
	LoadPortraitSceneLinksArray(obj, portraitSceneLinks);
}

void OBSBasic::ClearPortraitCanvasCollectionData()
{
	portraitSceneSignals.clear();
	portraitActiveSceneOwner = nullptr;
	{
		std::lock_guard<std::mutex> lock(portraitRenderMutex);
		portraitActiveScene = nullptr;
	}
	if (portraitPreview) {
		portraitPreview->ResetInteractionState();
	}
	portraitSavedCanvasUuid.clear();
	portraitActiveSceneUuid.clear();
	portraitSceneOrder.clear();
	portraitSceneLinks.Clear();
	portraitSceneHotkeyUuids.clear();
	if (portraitScenesList) {
		QSignalBlocker block(portraitScenesList);
		portraitScenesList->clear();
	}
	if (portraitSourcesTree) {
		portraitSourcesTree->Clear();
	}
}

static void HandlePortraitSceneSelectHotkey(void *handler_data, obs_hotkey_id, obs_hotkey_t *, bool pressed)
{
	if (!pressed) {
		return;
	}
	OBSBasic *main = OBSBasic::Get();
	if (!main || main->IsPortraitCanvasDeferredByPlugin()) {
		return;
	}
	const PortraitCanvasConfig cfg = main->GetPortraitCanvasConfig();
	if (!cfg.enabled || cfg.compositionMode != CompanionCompositionMode::IndependentScenes) {
		return;
	}
	auto *potentialSource = static_cast<obs_source_t *>(handler_data);
	OBSSourceAutoRelease src = obs_source_get_ref(potentialSource);
	if (!src || obs_source_removed(src.Get())) {
		return;
	}
	if (obs_scene_t *scene = obs_scene_from_source(src.Get())) {
		main->SetCurrentPortraitScene(scene);
		main->SaveProject();
	}
}

void OBSBasic::EnsurePortraitSceneHotkey(obs_source_t *sceneSource)
{
	if (!sceneSource) {
		return;
	}
	const char *uuid = obs_source_get_uuid(sceneSource);
	if (!uuid || !*uuid || !portraitSceneHotkeyUuids.insert(uuid).second) {
		return;
	}
	obs_hotkey_register_source(sceneSource, "OBSBasic.CompanionCanvas.SelectScene",
				   Str("Basic.PortraitCanvas.Hotkeys.SelectScene"), HandlePortraitSceneSelectHotkey,
				   sceneSource);
}

static std::map<std::string, std::string> CollectMainSceneNameMap()
{
	std::map<std::string, std::string> mainUuidToName;
	obs_enum_scenes(
		[](void *param, obs_source_t *src) {
			const char *u = obs_source_get_uuid(src);
			const char *n = obs_source_get_name(src);
			if (u && *u && n) {
				(*static_cast<std::map<std::string, std::string> *>(param))[u] = n;
			}
			return true;
		},
		&mainUuidToName);
	return mainUuidToName;
}

static QListWidgetItem *MakePortraitSceneListItem(const std::string &uuid, obs_scene_t *scene,
						  const CompanionSceneLinkMap &links,
						  const std::map<std::string, std::string> &mainUuidToName)
{
	const char *name = obs_source_get_name(obs_scene_get_source(scene));
	QString label = QT_UTF8(name ? name : "");
	QString tooltip;

	const std::vector<std::string> linkedMainUuids = links.MainScenesLinkedTo(uuid);
	QStringList mainNames;
	for (const std::string &mu : linkedMainUuids) {
		const auto mn = mainUuidToName.find(mu);
		if (mn != mainUuidToName.end()) {
			mainNames.push_back(QT_UTF8(mn->second.c_str()));
		}
	}
	if (!mainNames.isEmpty()) {
		label = QStringLiteral("🔗 ") + label;
		tooltip = QTStr("Basic.PortraitCanvas.LinkedToTooltip").arg(mainNames.join(QStringLiteral(", ")));
	}

	auto *item = new QListWidgetItem(label);
	item->setData(Qt::UserRole, QT_UTF8(uuid.c_str()));
	if (!tooltip.isEmpty()) {
		item->setToolTip(tooltip);
	}
	return item;
}

void OBSBasic::RefreshPortraitScenesList()
{
	if (!portraitScenesList) {
		return;
	}
	QSignalBlocker block(portraitScenesList);
	portraitScenesList->clear();

	OBSCanvas canvas = GetPortraitCanvas();
	if (!canvas) {
		SetOptionalButtonEnabled(portraitRemoveSceneBtn, false);
		SetOptionalButtonEnabled(portraitLinkSceneBtn, false);
		return;
	}

	const std::map<std::string, std::string> mainUuidToName = CollectMainSceneNameMap();
	const std::vector<OBSScene> scenes = CollectCanvasScenes(canvas);
	std::map<std::string, OBSScene> byUuid;
	std::vector<std::string> liveUuids;
	liveUuids.reserve(scenes.size());
	for (const OBSScene &s : scenes) {
		obs_source_t *sceneSrc = obs_scene_get_source(s);
		EnsurePortraitSceneHotkey(sceneSrc);
		const char *u = sceneSrc ? obs_source_get_uuid(sceneSrc) : nullptr;
		if (u && *u) {
			liveUuids.emplace_back(u);
			byUuid[u] = s;
		}
	}

	portraitSceneOrder = OrderCompanionSceneUuids(portraitSceneOrder, liveUuids);

	int activeRow = -1;
	for (const std::string &u : portraitSceneOrder) {
		const auto it = byUuid.find(u);
		if (it == byUuid.end()) {
			continue;
		}
		portraitScenesList->addItem(
			MakePortraitSceneListItem(u, it->second, portraitSceneLinks, mainUuidToName));
		if (u == portraitActiveSceneUuid) {
			activeRow = portraitScenesList->count() - 1;
		}
	}

	if (activeRow >= 0) {
		portraitScenesList->setCurrentRow(activeRow);
	} else if (portraitScenesList->count() > 0) {
		portraitScenesList->setCurrentRow(0);
	}

	SetOptionalButtonEnabled(portraitRemoveSceneBtn, portraitScenesList->count() > 1);
	SetOptionalButtonEnabled(portraitLinkSceneBtn, portraitScenesList->currentItem() != nullptr);
}

static OBSSceneItem SelectedPortraitSceneItem(obs_scene_t *scene, SourceTree *tree)
{
	if (!scene) {
		return nullptr;
	}
	if (tree && tree->selectionModel()) {
		const QModelIndexList selected = tree->selectionModel()->selectedIndexes();
		if (!selected.isEmpty()) {
			return tree->Get(selected.first().row());
		}
	}
	OBSSceneItem found;
	obs_scene_enum_items(
		scene,
		[](obs_scene_t *, obs_sceneitem_t *item, void *param) {
			if (obs_sceneitem_selected(item)) {
				*static_cast<OBSSceneItem *>(param) = item;
				return false;
			}
			return true;
		},
		&found);
	return found;
}

void OBSBasic::UpdatePortraitSourceToolbarState()
{
	OBSScene scene = GetCurrentPortraitScene();
	const bool hasSel = static_cast<bool>(SelectedPortraitSceneItem(scene, portraitSourcesTree));
	SetOptionalButtonEnabled(portraitRemoveSourceBtn, hasSel);
	SetOptionalButtonEnabled(portraitPropsSourceBtn, hasSel);
}

void OBSBasic::RefreshPortraitSourcesList()
{
	if (!portraitSourcesTree) {
		return;
	}
	if (portraitSourcesTree->IgnoreReorder()) {
		return;
	}
	portraitSourcesTree->RefreshItems();
	UpdatePortraitSourceToolbarState();
}

void OBSBasic::ShowPortraitSourceContextMenu(const QPoint &globalPos)
{
	QMenu menu(this);
	menu.addAction(QTStr("Add") + QStringLiteral("..."), this,
		       [this, globalPos]() { ShowAddPortraitSourceMenu(globalPos); });

	OBSScene scene = GetCurrentPortraitScene();
	OBSSceneItem selItem = SelectedPortraitSceneItem(scene, portraitSourcesTree);
	if (selItem) {
		const bool isLocked = obs_sceneitem_locked(selItem);
		const bool isVisible = obs_sceneitem_visible(selItem);

		menu.addSeparator();
		menu.addAction(QTStr("Properties"), this, [this]() { OpenSelectedPortraitSourceProperties(); });
		menu.addAction(QTStr("Filters"), this, [this]() { OpenSelectedPortraitSourceFilters(); });
		QMenu *txMenu = menu.addMenu(QTStr("Basic.PortraitCanvas.Transform"));
		txMenu->addAction(QTStr("Basic.MainMenu.Edit.Transform.EditTransform") + QStringLiteral("..."), this,
				  [this]() { OpenSelectedPortraitSourceTransform(); });
		txMenu->addSeparator();
		QAction *fitAct = txMenu->addAction(QTStr("Basic.PortraitCanvas.TransformFit"), this,
						    [this]() { FitSelectedPortraitSourceToCanvas(false); });
		QAction *centerAct = txMenu->addAction(QTStr("Basic.PortraitCanvas.TransformCenter"), this,
						       [this]() { FitSelectedPortraitSourceToCanvas(true); });
		QAction *resetAct = txMenu->addAction(QTStr("Basic.PortraitCanvas.TransformReset"), this,
						      [this]() { ResetSelectedPortraitSourceTransform(); });
		fitAct->setEnabled(!isLocked);
		centerAct->setEnabled(!isLocked);
		resetAct->setEnabled(!isLocked);
		menu.addSeparator();
		QAction *visAct = menu.addAction(QTStr("Basic.Main.Sources.Visibility"), this,
						 [this]() { ToggleSelectedPortraitSourceVisible(); });
		visAct->setCheckable(true);
		visAct->setChecked(isVisible);
		QAction *lockAct = menu.addAction(QTStr("Basic.PortraitCanvas.SourceLocked"), this,
						  [this]() { ToggleSelectedPortraitSourceLocked(); });
		lockAct->setCheckable(true);
		lockAct->setChecked(isLocked);
		menu.addAction(QTStr("MoveUp"), this, [this]() { MoveSelectedPortraitSource(OBS_ORDER_MOVE_UP); });
		menu.addAction(QTStr("MoveDown"), this, [this]() { MoveSelectedPortraitSource(OBS_ORDER_MOVE_DOWN); });
		menu.addSeparator();
		menu.addAction(QTStr("Remove"), this, [this]() { RemoveSelectedPortraitSource(); });
	}
	menu.exec(globalPos);
}

void OBSBasic::AddPortraitScene()
{
	OBSCanvas canvas = GetPortraitCanvas();
	if (!canvas || IsPortraitCanvasDeferredByPlugin()) {
		return;
	}

	std::vector<std::string> existingNames;
	for (const OBSScene &s : CollectCanvasScenes(canvas)) {
		if (const char *n = obs_source_get_name(obs_scene_get_source(s)); n && *n) {
			existingNames.emplace_back(n);
		}
	}
	const std::string suggested = UniqueCompanionSceneName("Vertical Scene", existingNames);

	std::string chosenName;
	if (!NameDialog::AskForName(this, QTStr("Basic.PortraitCanvas.AddSceneTitle"),
				    QTStr("Basic.PortraitCanvas.AddScenePrompt"), chosenName,
				    QT_UTF8(suggested.c_str()))) {
		return;
	}
	if (chosenName.empty()) {
		return;
	}
	if (std::find(existingNames.begin(), existingNames.end(), chosenName) != existingNames.end()) {
		OBSMessageBox::warning(this, QTStr("Basic.PortraitCanvas.AddSceneTitle"),
				       QTStr("Basic.PortraitCanvas.SceneNameExists"));
		return;
	}

	OBSSceneAutoRelease created = obs_canvas_scene_create(canvas, chosenName.c_str());
	if (!created) {
		return;
	}
	if (const char *u = obs_source_get_uuid(obs_scene_get_source(created)); u && *u) {
		portraitSceneOrder.emplace_back(u);
	}
	SetCurrentPortraitScene(created);
	SaveProject();
}

void OBSBasic::RemoveSelectedPortraitScene()
{
	OBSCanvas canvas = GetPortraitCanvas();
	if (!canvas || !portraitScenesList || !portraitScenesList->currentItem() || portraitScenesList->count() <= 1) {
		return;
	}
	const std::string targetUuid = QT_TO_UTF8(portraitScenesList->currentItem()->data(Qt::UserRole).toString());
	OBSScene scene = FindCanvasSceneByUuid(canvas, targetUuid);
	if (!scene) {
		return;
	}

	portraitSceneLinks.RemoveVerticalScene(targetUuid);
	portraitSceneHotkeyUuids.erase(targetUuid);
	portraitSceneOrder.erase(std::remove(portraitSceneOrder.begin(), portraitSceneOrder.end(), targetUuid),
				 portraitSceneOrder.end());

	const bool wasActive = (targetUuid == portraitActiveSceneUuid);
	if (wasActive) {
		portraitSceneSignals.clear();
		portraitActiveSceneOwner = nullptr;
		{
			std::lock_guard<std::mutex> lock(portraitRenderMutex);
			portraitActiveScene = nullptr;
		}
		if (portraitPreview) {
			portraitPreview->ResetInteractionState();
		}
		portraitActiveSceneUuid.clear();
		obs_canvas_set_channel(canvas, 0, nullptr);
	}

	obs_source_remove(obs_scene_get_source(scene));

	if (wasActive) {
		EnsurePortraitIndependentScene();
	} else {
		RefreshPortraitScenesList();
	}
	SaveProject();
}

void OBSBasic::RenameSelectedPortraitScene()
{
	OBSCanvas canvas = GetPortraitCanvas();
	if (!canvas || !portraitScenesList || !portraitScenesList->currentItem()) {
		return;
	}
	const std::string targetUuid = QT_TO_UTF8(portraitScenesList->currentItem()->data(Qt::UserRole).toString());
	OBSScene scene = FindCanvasSceneByUuid(canvas, targetUuid);
	if (!scene) {
		return;
	}
	obs_source_t *src = obs_scene_get_source(scene);
	const char *curName = obs_source_get_name(src);

	std::string newName;
	if (!NameDialog::AskForName(this, QTStr("Basic.PortraitCanvas.RenameSceneTitle"),
				    QTStr("Basic.PortraitCanvas.RenameScenePrompt"), newName,
				    QT_UTF8(curName ? curName : ""))) {
		return;
	}
	if (newName.empty() || (curName && newName == curName)) {
		return;
	}

	for (const OBSScene &other : CollectCanvasScenes(canvas)) {
		const char *n = obs_source_get_name(obs_scene_get_source(other));
		if (n && newName == n) {
			OBSMessageBox::warning(this, QTStr("Basic.PortraitCanvas.RenameSceneTitle"),
					       QTStr("Basic.PortraitCanvas.SceneNameExists"));
			return;
		}
	}

	obs_source_set_name(src, newName.c_str());
	RefreshPortraitScenesList();
	SaveProject();
}

void OBSBasic::MoveSelectedPortraitScene(int delta)
{
	if (!portraitScenesList || !portraitScenesList->currentItem()) {
		return;
	}
	const std::string targetUuid = QT_TO_UTF8(portraitScenesList->currentItem()->data(Qt::UserRole).toString());
	auto it = std::find(portraitSceneOrder.begin(), portraitSceneOrder.end(), targetUuid);
	if (it == portraitSceneOrder.end()) {
		return;
	}
	const std::ptrdiff_t idx = std::distance(portraitSceneOrder.begin(), it);
	const std::ptrdiff_t nextIdx = idx + delta;
	if (nextIdx < 0 || static_cast<std::size_t>(nextIdx) >= portraitSceneOrder.size()) {
		return;
	}
	std::swap(portraitSceneOrder[static_cast<std::size_t>(idx)],
		  portraitSceneOrder[static_cast<std::size_t>(nextIdx)]);
	RefreshPortraitScenesList();
	SaveProject();
}

static QString EscapeMenuActionText(const std::string &raw)
{
	return QT_UTF8(raw.c_str()).replace(QStringLiteral("&"), QStringLiteral("&&"));
}

static std::string UniqueGlobalSourceName(const std::string &baseName)
{
	std::string prefix = baseName.empty() ? std::string("Source") : baseName;
	{
		OBSSourceAutoRelease existing = obs_get_source_by_name(prefix.c_str());
		if (!existing) {
			return prefix;
		}
	}
	for (std::size_t idx = 2; idx < 10000; ++idx) {
		std::string candidate = prefix + " " + std::to_string(idx);
		OBSSourceAutoRelease existing = obs_get_source_by_name(candidate.c_str());
		if (!existing) {
			return candidate;
		}
	}
	return prefix;
}

void OBSBasic::ShowPortraitSceneLinkMenu(const QPoint &globalPos)
{
	if (!portraitScenesList || !portraitScenesList->currentItem()) {
		return;
	}
	const std::string vertUuid = QT_TO_UTF8(portraitScenesList->currentItem()->data(Qt::UserRole).toString());
	if (vertUuid.empty()) {
		return;
	}

	struct MainSceneInfo {
		std::string uuid;
		std::string name;
	};
	std::vector<MainSceneInfo> mainScenes;
	obs_enum_scenes(
		[](void *param, obs_source_t *src) {
			const char *u = obs_source_get_uuid(src);
			const char *n = obs_source_get_name(src);
			if (u && *u && n) {
				static_cast<std::vector<MainSceneInfo> *>(param)->push_back({u, n});
			}
			return true;
		},
		&mainScenes);

	QMenu menu(this);
	for (const MainSceneInfo &ms : mainScenes) {
		const bool isLinkedHere = (portraitSceneLinks.ResolveVerticalForMain(ms.uuid) == vertUuid);
		QAction *act = menu.addAction(EscapeMenuActionText(ms.name));
		act->setCheckable(true);
		act->setChecked(isLinkedHere);
		connect(act, &QAction::triggered, this, [this, mainUuid = ms.uuid, vertUuid, isLinkedHere]() {
			if (isLinkedHere) {
				portraitSceneLinks.ClearMainLink(mainUuid);
			} else {
				portraitSceneLinks.SetLink(mainUuid, vertUuid);
			}
			RefreshPortraitScenesList();
			SaveProject();
			if (portraitCanvasConfig.linkScenesToMain) {
				OnMainSceneChangedForPortraitCanvas();
			}
		});
	}

	if (portraitSceneLinks.IsVerticalLinked(vertUuid)) {
		menu.addSeparator();
		menu.addAction(QTStr("Basic.PortraitCanvas.UnlinkAll"), this, [this, vertUuid]() {
			portraitSceneLinks.RemoveVerticalScene(vertUuid);
			RefreshPortraitScenesList();
			SaveProject();
		});
	}

	menu.exec(globalPos);
}

struct PortraitExistingSourceInfo {
	std::string name;
	OBSSource source;
};

static std::vector<PortraitExistingSourceInfo> CollectExistingInputSources()
{
	std::vector<PortraitExistingSourceInfo> existingSources;
	obs_enum_sources(
		[](void *param, obs_source_t *src) {
			const uint32_t caps = obs_source_get_output_flags(src);
			if ((caps & OBS_SOURCE_CAP_DISABLED) != 0 ||
			    obs_source_get_type(src) != OBS_SOURCE_TYPE_INPUT) {
				return true;
			}
			if (const char *n = obs_source_get_name(src); n && *n) {
				static_cast<std::vector<PortraitExistingSourceInfo> *>(param)->push_back(
					{n, OBSSource(src)});
			}
			return true;
		},
		&existingSources);
	std::sort(existingSources.begin(), existingSources.end(),
		  [](const PortraitExistingSourceInfo &a, const PortraitExistingSourceInfo &b) {
			  return a.name < b.name;
		  });
	return existingSources;
}

static bool PromptUniqueNewSourceName(QWidget *parent, const std::string &displayName, std::string &chosenName)
{
	std::string suggested = UniqueGlobalSourceName(displayName);
	for (;;) {
		if (!NameDialog::AskForName(parent, QTStr("Basic.PortraitCanvas.NewSourceTitle"),
					    QTStr("Basic.PortraitCanvas.NewSourcePrompt"), chosenName,
					    QT_UTF8(suggested.c_str()))) {
			return false;
		}
		if (chosenName.empty()) {
			OBSMessageBox::warning(parent, QTStr("Basic.PortraitCanvas.NewSourceTitle"),
					       QTStr("NoNameEntered.Text"));
			continue;
		}
		if (OBSSourceAutoRelease existing = obs_get_source_by_name(chosenName.c_str())) {
			OBSMessageBox::warning(parent, QTStr("Basic.PortraitCanvas.NewSourceTitle"),
					       QTStr("NameExists.Text"));
			suggested = UniqueGlobalSourceName(chosenName);
			continue;
		}
		return true;
	}
}

static void CreateAndAddNewPortraitSource(OBSBasic *main, const std::string &typeId, const std::string &displayName)
{
	if (!main->GetCurrentPortraitScene()) {
		return;
	}
	std::string chosenName;
	if (!PromptUniqueNewSourceName(main, displayName, chosenName)) {
		return;
	}
	OBSScene cur = main->GetCurrentPortraitScene();
	if (!cur) {
		return;
	}
	OBSSourceAutoRelease created = obs_source_create(typeId.c_str(), chosenName.c_str(), nullptr, nullptr);
	if (!created) {
		return;
	}
	obs_scene_add(cur, created);
	main->RefreshPortraitSourcesList();
	main->SaveProject();
	main->CreatePropertiesWindow(created);
}

static void PopulateExistingPortraitSourcesSubmenu(OBSBasic *main, QMenu *existingMenu)
{
	const std::vector<PortraitExistingSourceInfo> existingSources = CollectExistingInputSources();
	if (existingSources.empty()) {
		QAction *emptyAct = existingMenu->addAction(QTStr("Basic.PortraitCanvas.NoExistingSources"));
		emptyAct->setEnabled(false);
		return;
	}
	for (const PortraitExistingSourceInfo &info : existingSources) {
		existingMenu->addAction(EscapeMenuActionText(info.name), main, [main, src = info.source]() {
			OBSScene cur = main->GetCurrentPortraitScene();
			if (cur && src && !obs_source_removed(src)) {
				obs_scene_add(cur, src);
				main->RefreshPortraitSourcesList();
				main->SaveProject();
			}
		});
	}
}

static void PopulateNewPortraitSourcesSubmenu(OBSBasic *main, QMenu *newMenu)
{
	struct InputTypeInfo {
		std::string id;
		std::string displayName;
	};
	std::vector<InputTypeInfo> types;
	size_t idx = 0;
	const char *typeId = nullptr;
	const char *unversioned = nullptr;
	while (obs_enum_input_types2(idx++, &typeId, &unversioned)) {
		if (!typeId || !*typeId) {
			continue;
		}
		const uint32_t caps = obs_get_source_output_flags(typeId);
		if ((caps & (OBS_SOURCE_CAP_DISABLED | OBS_SOURCE_DEPRECATED)) != 0) {
			continue;
		}
		const char *disp = obs_source_get_display_name(typeId);
		types.push_back({typeId, (disp && *disp) ? std::string(disp) : std::string(typeId)});
	}
	std::sort(types.begin(), types.end(),
		  [](const InputTypeInfo &a, const InputTypeInfo &b) { return a.displayName < b.displayName; });

	for (const InputTypeInfo &t : types) {
		newMenu->addAction(EscapeMenuActionText(t.displayName), main,
				   [main, id = t.id, disp = t.displayName]() {
					   CreateAndAddNewPortraitSource(main, id, disp);
				   });
	}
}

void OBSBasic::ShowAddPortraitSourceMenu(const QPoint &globalPos)
{
	if (!GetCurrentPortraitScene()) {
		return;
	}
	QMenu menu(this);
	PopulateExistingPortraitSourcesSubmenu(this, menu.addMenu(QTStr("Basic.PortraitCanvas.AddExistingSource")));
	PopulateNewPortraitSourcesSubmenu(this, menu.addMenu(QTStr("Basic.PortraitCanvas.CreateNewSource")));
	menu.exec(globalPos);
}

void OBSBasic::RemoveSelectedPortraitSource()
{
	OBSScene scene = GetCurrentPortraitScene();
	OBSSceneItem item = SelectedPortraitSceneItem(scene, portraitSourcesTree);
	if (!item) {
		return;
	}
	obs_sceneitem_remove(item);
	RefreshPortraitSourcesList();
	SaveProject();
}

void OBSBasic::MoveSelectedPortraitSource(obs_order_movement movement)
{
	OBSScene scene = GetCurrentPortraitScene();
	OBSSceneItem item = SelectedPortraitSceneItem(scene, portraitSourcesTree);
	if (!item) {
		return;
	}
	obs_sceneitem_set_order(item, movement);
	RefreshPortraitSourcesList();
	SaveProject();
}

void OBSBasic::ToggleSelectedPortraitSourceVisible()
{
	OBSScene scene = GetCurrentPortraitScene();
	OBSSceneItem item = SelectedPortraitSceneItem(scene, portraitSourcesTree);
	if (!item) {
		return;
	}
	obs_sceneitem_set_visible(item, !obs_sceneitem_visible(item));
	RefreshPortraitSourcesList();
	SaveProject();
}

void OBSBasic::ToggleSelectedPortraitSourceLocked()
{
	OBSScene scene = GetCurrentPortraitScene();
	OBSSceneItem item = SelectedPortraitSceneItem(scene, portraitSourcesTree);
	if (!item) {
		return;
	}
	obs_sceneitem_set_locked(item, !obs_sceneitem_locked(item));
	RefreshPortraitSourcesList();
	SaveProject();
}

void OBSBasic::OpenSelectedPortraitSourceProperties()
{
	OBSScene scene = GetCurrentPortraitScene();
	OBSSceneItem item = SelectedPortraitSceneItem(scene, portraitSourcesTree);
	if (!item) {
		return;
	}
	if (obs_source_t *src = obs_sceneitem_get_source(item)) {
		CreatePropertiesWindow(src);
	}
}

void OBSBasic::OpenSelectedPortraitSourceFilters()
{
	OBSScene scene = GetCurrentPortraitScene();
	OBSSceneItem item = SelectedPortraitSceneItem(scene, portraitSourcesTree);
	if (!item) {
		return;
	}
	if (obs_source_t *src = obs_sceneitem_get_source(item)) {
		CreateFiltersWindow(src);
	}
}

void OBSBasic::OpenSelectedPortraitSourceTransform()
{
	OBSScene scene = GetCurrentPortraitScene();
	OBSSceneItem item = SelectedPortraitSceneItem(scene, portraitSourcesTree);
	if (!item) {
		return;
	}
	if (transformWindow) {
		transformWindow->close();
	}
	transformWindow = new OBSBasicTransform(item, this);
	if (portraitScenesList) {
		connect(portraitScenesList.data(), &QListWidget::currentItemChanged, transformWindow.data(),
			&QDialog::close);
	}
	transformWindow->show();
	transformWindow->setAttribute(Qt::WA_DeleteOnClose, true);
}

void OBSBasic::FitSelectedPortraitSourceToCanvas(bool centerOnly)
{
	OBSCanvas canvas = GetPortraitCanvas();
	OBSScene scene = GetCurrentPortraitScene();
	OBSSceneItem item = SelectedPortraitSceneItem(scene, portraitSourcesTree);
	if (!canvas || !item || obs_sceneitem_locked(item)) {
		return;
	}
	obs_video_info ovi = {};
	if (!obs_canvas_get_video_info(canvas, &ovi) || ovi.base_width == 0 || ovi.base_height == 0) {
		return;
	}

	if (centerOnly) {
		obs_transform_info info = {};
		obs_sceneitem_get_info2(item, &info);
		info.pos.x = static_cast<float>(ovi.base_width) * 0.5f;
		info.pos.y = static_cast<float>(ovi.base_height) * 0.5f;
		info.alignment = OBS_ALIGN_CENTER;
		obs_sceneitem_set_info2(item, &info);
	} else {
		obs_transform_info info = {};
		info.pos.x = 0.0f;
		info.pos.y = 0.0f;
		info.rot = 0.0f;
		info.scale.x = 1.0f;
		info.scale.y = 1.0f;
		info.alignment = OBS_ALIGN_TOP | OBS_ALIGN_LEFT;
		info.bounds_type = OBS_BOUNDS_SCALE_INNER;
		info.bounds_alignment = OBS_ALIGN_CENTER;
		info.bounds.x = static_cast<float>(ovi.base_width);
		info.bounds.y = static_cast<float>(ovi.base_height);
		obs_sceneitem_set_info2(item, &info);
	}
	SaveProject();
}

void OBSBasic::ResetSelectedPortraitSourceTransform()
{
	OBSScene scene = GetCurrentPortraitScene();
	OBSSceneItem item = SelectedPortraitSceneItem(scene, portraitSourcesTree);
	if (!item || obs_sceneitem_locked(item)) {
		return;
	}
	obs_transform_info info = {};
	info.scale.x = 1.0f;
	info.scale.y = 1.0f;
	info.alignment = OBS_ALIGN_TOP | OBS_ALIGN_LEFT;
	info.bounds_type = OBS_BOUNDS_NONE;
	info.bounds_alignment = OBS_ALIGN_CENTER;
	obs_sceneitem_set_info2(item, &info);
	obs_sceneitem_crop crop = {};
	obs_sceneitem_set_crop(item, &crop);
	SaveProject();
}
