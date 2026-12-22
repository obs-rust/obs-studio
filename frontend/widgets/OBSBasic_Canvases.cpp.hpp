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
		portraitActiveScene = nullptr;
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
	portraitSceneSignals.clear();
	portraitActiveSceneOwner = nullptr;
	portraitActiveScene = nullptr;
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

OBSScene OBSBasic::GetCurrentPortraitScene() const
{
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

	QHBoxLayout *modeRow = new QHBoxLayout();
	modeRow->setContentsMargins(0, 0, 0, 0);
	modeRow->addWidget(new QLabel(QTStr("Basic.PortraitCanvas.Mode"), container));
	portraitModeCombo = new QComboBox(container);
	portraitModeCombo->setObjectName(QStringLiteral("portraitModeCombo"));
	portraitModeCombo->addItem(QTStr("Basic.PortraitCanvas.ModeMirror"),
				   static_cast<int>(CompanionCompositionMode::Mirror));
	portraitModeCombo->addItem(QTStr("Basic.PortraitCanvas.ModeIndependent"),
				   static_cast<int>(CompanionCompositionMode::IndependentScenes));
	connect(portraitModeCombo.data(), QOverload<int>::of(&QComboBox::currentIndexChanged), this, [this](int index) {
		if (!portraitModeCombo || index < 0) {
			return;
		}
		SetPortraitCompositionMode(
			CompanionCompositionModeFromSaved(portraitModeCombo->itemData(index).toInt()));
	});
	modeRow->addWidget(portraitModeCombo, 1);
	layout->addLayout(modeRow);

	portraitMirrorControls = new QWidget(container);
	QHBoxLayout *fitRow = new QHBoxLayout(portraitMirrorControls);
	fitRow->setContentsMargins(0, 0, 0, 0);
	fitRow->addWidget(new QLabel(QTStr("Basic.PortraitCanvas.Scaling"), portraitMirrorControls));
	portraitFitCombo = new QComboBox(portraitMirrorControls);
	portraitFitCombo->addItem(QTStr("Basic.PortraitCanvas.ScaleFill"), static_cast<int>(PortraitFitMode::Fill));
	portraitFitCombo->addItem(QTStr("Basic.PortraitCanvas.ScaleFit"), static_cast<int>(PortraitFitMode::Fit));
	connect(portraitFitCombo.data(), QOverload<int>::of(&QComboBox::currentIndexChanged), this, [this](int index) {
		if (!portraitFitCombo || index < 0) {
			return;
		}
		SetPortraitFitMode(PortraitFitModeFromSaved(portraitFitCombo->itemData(index).toInt()));
	});
	fitRow->addWidget(portraitFitCombo, 1);
	layout->addWidget(portraitMirrorControls);

	portraitIndependentWorkspace = new QWidget(container);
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

	/* Vertical Scenes header + toolbar */
	QHBoxLayout *scenesHeader = new QHBoxLayout();
	scenesHeader->setContentsMargins(0, 0, 0, 0);
	scenesHeader->setSpacing(4);
	QLabel *scenesTitle = new QLabel(QTStr("Basic.PortraitCanvas.VerticalScenes"), portraitIndependentWorkspace);
	scenesHeader->addWidget(scenesTitle, 1);

	auto makeIconToolBtn = [](QWidget *parent, const char *iconClass, const QString &fallbackText,
				  const QString &tip, const QString &objName) {
		QPushButton *btn = new QPushButton(parent);
		btn->setObjectName(objName);
		btn->setToolTip(tip);
		btn->setAccessibleName(tip);
		btn->setFixedSize(26, 24);
		if (iconClass && *iconClass) {
			btn->setProperty("class", QStringLiteral("btn-tool ") + QString::fromLatin1(iconClass));
		} else {
			btn->setProperty("class", QStringLiteral("btn-tool"));
			btn->setText(fallbackText);
			btn->setStyleSheet(QStringLiteral("QPushButton { padding: 0px; min-width: 24px; }"));
		}
		return btn;
	};

	QPushButton *addSceneBtn = makeIconToolBtn(portraitIndependentWorkspace, "icon-plus", QStringLiteral("+"),
						   QTStr("Basic.PortraitCanvas.AddSceneTitle"),
						   QStringLiteral("portraitAddSceneBtn"));
	connect(addSceneBtn, &QPushButton::clicked, this, [this]() { AddPortraitScene(); });
	scenesHeader->addWidget(addSceneBtn);

	portraitRemoveSceneBtn = makeIconToolBtn(portraitIndependentWorkspace, "icon-trash", QStringLiteral("−"),
						 QTStr("Remove"), QStringLiteral("portraitRemoveSceneBtn"));
	connect(portraitRemoveSceneBtn.data(), &QPushButton::clicked, this,
		[this]() { RemoveSelectedPortraitScene(); });
	scenesHeader->addWidget(portraitRemoveSceneBtn);

	portraitLinkSceneBtn = makeIconToolBtn(portraitIndependentWorkspace, nullptr, QStringLiteral("🔗"),
					       QTStr("Basic.PortraitCanvas.LinkTooltip"),
					       QStringLiteral("portraitLinkSceneBtn"));
	connect(portraitLinkSceneBtn.data(), &QPushButton::clicked, this, [this]() {
		if (portraitLinkSceneBtn) {
			ShowPortraitSceneLinkMenu(
				portraitLinkSceneBtn->mapToGlobal(QPoint(0, portraitLinkSceneBtn->height())));
		}
	});
	scenesHeader->addWidget(portraitLinkSceneBtn);

	QPushButton *sceneUpBtn = makeIconToolBtn(portraitIndependentWorkspace, "icon-up", QStringLiteral("▲"),
						  QTStr("MoveUp"), QStringLiteral("portraitSceneUpBtn"));
	connect(sceneUpBtn, &QPushButton::clicked, this, [this]() { MoveSelectedPortraitScene(-1); });
	scenesHeader->addWidget(sceneUpBtn);

	QPushButton *sceneDownBtn = makeIconToolBtn(portraitIndependentWorkspace, "icon-down", QStringLiteral("▼"),
						    QTStr("MoveDown"), QStringLiteral("portraitSceneDownBtn"));
	connect(sceneDownBtn, &QPushButton::clicked, this, [this]() { MoveSelectedPortraitScene(1); });
	scenesHeader->addWidget(sceneDownBtn);
	wsLayout->addLayout(scenesHeader);

	portraitScenesList = new QListWidget(portraitIndependentWorkspace);
	portraitScenesList->setObjectName(QStringLiteral("portraitScenesList"));
	portraitScenesList->setMinimumHeight(88);
	portraitScenesList->setMaximumHeight(130);
	portraitScenesList->setContextMenuPolicy(Qt::CustomContextMenu);
	connect(portraitScenesList.data(), &QListWidget::currentItemChanged, this,
		[this](QListWidgetItem *current, QListWidgetItem *) {
			if (!current) {
				return;
			}
			OBSCanvas canvas = GetPortraitCanvas();
			if (!canvas) {
				return;
			}
			const std::string targetUuid = QT_TO_UTF8(current->data(Qt::UserRole).toString());
			if (targetUuid.empty() || targetUuid == portraitActiveSceneUuid) {
				return;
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
				SetCurrentPortraitScene(ctx.found);
				SaveProject();
			}
		});
	connect(portraitScenesList.data(), &QListWidget::customContextMenuRequested, this, [this](const QPoint &pos) {
		if (!portraitScenesList) {
			return;
		}
		QMenu menu(this);
		menu.addAction(QTStr("Basic.PortraitCanvas.AddSceneTitle"), this, [this]() { AddPortraitScene(); });
		if (portraitScenesList->currentItem()) {
			menu.addAction(QTStr("Rename"), this, [this]() { RenameSelectedPortraitScene(); });
			menu.addAction(QTStr("Basic.PortraitCanvas.LinkToMain") + QStringLiteral("..."), this,
				       [this, pos]() {
					       ShowPortraitSceneLinkMenu(portraitScenesList->mapToGlobal(pos));
				       });
			if (portraitScenesList->count() > 1) {
				menu.addSeparator();
				menu.addAction(QTStr("Remove"), this, [this]() { RemoveSelectedPortraitScene(); });
			}
		}
		menu.exec(portraitScenesList->mapToGlobal(pos));
	});
	wsLayout->addWidget(portraitScenesList);

	/* Vertical Sources header + toolbar */
	QHBoxLayout *sourcesHeader = new QHBoxLayout();
	sourcesHeader->setContentsMargins(0, 0, 0, 0);
	sourcesHeader->setSpacing(4);
	QLabel *sourcesTitle = new QLabel(QTStr("Basic.PortraitCanvas.VerticalSources"), portraitIndependentWorkspace);
	sourcesHeader->addWidget(sourcesTitle, 1);

	QPushButton *addSourceBtn = makeIconToolBtn(portraitIndependentWorkspace, "icon-plus", QStringLiteral("+"),
						    QTStr("Add"), QStringLiteral("portraitAddSourceBtn"));
	connect(addSourceBtn, &QPushButton::clicked, this, [this, addSourceBtn]() {
		ShowAddPortraitSourceMenu(addSourceBtn->mapToGlobal(QPoint(0, addSourceBtn->height())));
	});
	sourcesHeader->addWidget(addSourceBtn);

	portraitRemoveSourceBtn = makeIconToolBtn(portraitIndependentWorkspace, "icon-trash", QStringLiteral("−"),
						  QTStr("Remove"), QStringLiteral("portraitRemoveSourceBtn"));
	connect(portraitRemoveSourceBtn.data(), &QPushButton::clicked, this,
		[this]() { RemoveSelectedPortraitSource(); });
	sourcesHeader->addWidget(portraitRemoveSourceBtn);

	portraitPropsSourceBtn = makeIconToolBtn(portraitIndependentWorkspace, "icon-gear", QStringLiteral("⚙"),
						 QTStr("Properties"), QStringLiteral("portraitPropsSourceBtn"));
	connect(portraitPropsSourceBtn.data(), &QPushButton::clicked, this,
		[this]() { OpenSelectedPortraitSourceProperties(); });
	sourcesHeader->addWidget(portraitPropsSourceBtn);

	QPushButton *srcUpBtn = makeIconToolBtn(portraitIndependentWorkspace, "icon-up", QStringLiteral("▲"),
						QTStr("MoveUp"), QStringLiteral("portraitSourceUpBtn"));
	connect(srcUpBtn, &QPushButton::clicked, this, [this]() { MoveSelectedPortraitSource(OBS_ORDER_MOVE_UP); });
	sourcesHeader->addWidget(srcUpBtn);

	QPushButton *srcDownBtn = makeIconToolBtn(portraitIndependentWorkspace, "icon-down", QStringLiteral("▼"),
						  QTStr("MoveDown"), QStringLiteral("portraitSourceDownBtn"));
	connect(srcDownBtn, &QPushButton::clicked, this, [this]() { MoveSelectedPortraitSource(OBS_ORDER_MOVE_DOWN); });
	sourcesHeader->addWidget(srcDownBtn);
	wsLayout->addLayout(sourcesHeader);

	portraitSourcesList = new QListWidget(portraitIndependentWorkspace);
	portraitSourcesList->setObjectName(QStringLiteral("portraitSourcesList"));
	portraitSourcesList->setMinimumHeight(96);
	portraitSourcesList->setMaximumHeight(150);
	portraitSourcesList->setContextMenuPolicy(Qt::CustomContextMenu);
	connect(portraitSourcesList.data(), &QListWidget::itemChanged, this, [this](QListWidgetItem *item) {
		if (!item) {
			return;
		}
		OBSScene scene = GetCurrentPortraitScene();
		if (!scene) {
			return;
		}
		const int64_t itemId = item->data(Qt::UserRole).toLongLong();
		obs_sceneitem_t *sceneItem = obs_scene_find_sceneitem_by_id(scene, itemId);
		if (!sceneItem) {
			return;
		}
		const bool wantVisible = (item->checkState() == Qt::Checked);
		if (obs_sceneitem_visible(sceneItem) != wantVisible) {
			obs_sceneitem_set_visible(sceneItem, wantVisible);
			SaveProject();
		}
	});
	connect(portraitSourcesList.data(), &QListWidget::itemDoubleClicked, this,
		[this](QListWidgetItem *) { OpenSelectedPortraitSourceProperties(); });
	connect(portraitSourcesList.data(), &QListWidget::currentRowChanged, this, [this](int) {
		const bool hasSel = portraitSourcesList && portraitSourcesList->currentItem() != nullptr;
		if (portraitRemoveSourceBtn) {
			portraitRemoveSourceBtn->setEnabled(hasSel);
		}
		if (portraitPropsSourceBtn) {
			portraitPropsSourceBtn->setEnabled(hasSel);
		}
	});
	connect(portraitSourcesList.data(), &QListWidget::customContextMenuRequested, this, [this](const QPoint &pos) {
		if (!portraitSourcesList) {
			return;
		}
		QMenu menu(this);
		menu.addAction(QTStr("Add") + QStringLiteral("..."), this,
			       [this, pos]() { ShowAddPortraitSourceMenu(portraitSourcesList->mapToGlobal(pos)); });
		if (portraitSourcesList->currentItem()) {
			OBSScene scene = GetCurrentPortraitScene();
			const int64_t itemId = portraitSourcesList->currentItem()->data(Qt::UserRole).toLongLong();
			obs_sceneitem_t *selItem = scene ? obs_scene_find_sceneitem_by_id(scene, itemId) : nullptr;
			const bool isLocked = selItem && obs_sceneitem_locked(selItem);
			const bool isVisible = selItem && obs_sceneitem_visible(selItem);

			menu.addSeparator();
			menu.addAction(QTStr("Properties"), this, [this]() { OpenSelectedPortraitSourceProperties(); });
			menu.addAction(QTStr("Filters"), this, [this]() { OpenSelectedPortraitSourceFilters(); });
			QMenu *txMenu = menu.addMenu(QTStr("Basic.PortraitCanvas.Transform"));
			txMenu->addAction(QTStr("Basic.MainMenu.Edit.Transform.EditTransform") + QStringLiteral("..."),
					  this, [this]() { OpenSelectedPortraitSourceTransform(); });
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
			menu.addAction(QTStr("MoveUp"), this,
				       [this]() { MoveSelectedPortraitSource(OBS_ORDER_MOVE_UP); });
			menu.addAction(QTStr("MoveDown"), this,
				       [this]() { MoveSelectedPortraitSource(OBS_ORDER_MOVE_DOWN); });
			menu.addSeparator();
			menu.addAction(QTStr("Remove"), this, [this]() { RemoveSelectedPortraitSource(); });
		}
		menu.exec(portraitSourcesList->mapToGlobal(pos));
	});
	wsLayout->addWidget(portraitSourcesList);

	portraitIndependentWorkspace->hide();
	layout->addWidget(portraitIndependentWorkspace);

	portraitCanvasDock->setWidget(container);
	SyncPortraitCanvasFromProfile();
}

void OBSBasic::RenderPortraitPreview(void *data, uint32_t cx, uint32_t cy)
{
	OBSBasic *window = static_cast<OBSBasic *>(data);
	if (!window->portraitCanvasConfig.enabled || window->IsPortraitCanvasDeferredByPlugin()) {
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

	const bool enabledChanged = (portraitCanvasConfig.enabled != enabled);
	portraitCanvasConfig.enabled = enabled;
	if (enabledChanged) {
		SavePortraitCanvasConfig();
	}

	if (!enabled) {
		OBSCanvas existing = GetPortraitCanvas();
		ClearPortraitCanvasMirror();
		portraitSceneSignals.clear();
		portraitActiveSceneOwner = nullptr;
		if (existing && CountCanvasScenes(existing) > 0) {
			/* Preserve saved vertical scenes when disabling (#7471). */
			obs_canvas_set_channel(existing, 0, nullptr);
		} else {
			portraitActiveScene = nullptr;
			portraitCanvas = nullptr;
			if (existing) {
				RemoveCanvas(existing);
			}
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
		canvas = FindExistingCompanionCanvas(canvases, portraitSavedCanvasUuid);
	}

	if (!canvas) {
		/* ACTIVATE | SCENE_REF without MIX_AUDIO: sources render and activate
		 * on the companion canvas, scene collections persist its scenes, and
		 * audio is never double-mixed with main. */
		const OBS::Canvas &added = AddCanvas(targetName, &companionOvi, ACTIVATE | SCENE_REF);
		canvas = OBSCanvas(added);
	} else {
		obs_canvas_set_name(canvas, targetName);
		if (!obs_canvas_reset_video(canvas, &companionOvi) && !obs_canvas_has_video(canvas)) {
			blog(LOG_WARNING,
			     "Companion canvas video reset failed while video is active; leaving disabled");
			portraitCanvasConfig.enabled = false;
			if (enabledChanged) {
				SavePortraitCanvasConfig();
			}
			ShowStatusBarMessage(QTStr("Basic.PortraitCanvas.VideoResetBusy"));
			UpdatePortraitCanvasDockUI();
			return;
		}
	}

	if (canvas) {
		portraitCanvas = OBSGetWeakRef(canvas);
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
	SavePortraitCanvasConfig();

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

	auto isVideoBusy = [this]() {
		return obs_video_active() ||
		       (outputHandler && (outputHandler->Active() || outputHandler->CompanionRecordingActive() ||
					  outputHandler->CompanionStreamingActive()));
	};
	const bool videoBusyAtOpen = isVideoBusy();

	QDialog dlg(this);
	dlg.setWindowTitle(QTStr("Basic.PortraitCanvas.SettingsTitle"));
	dlg.setMinimumWidth(460);

	auto *root = new QVBoxLayout(&dlg);
	root->setSpacing(10);

	/* Section 1: Canvas & Video */
	auto *videoGroup = new QGroupBox(QTStr("Basic.PortraitCanvas.Settings.CanvasVideo"), &dlg);
	auto *videoForm = new QFormLayout(videoGroup);

	auto *resCombo = new QComboBox(videoGroup);
	resCombo->addItem(QTStr("Basic.PortraitCanvas.Settings.ResolutionAuto"), QSize(0, 0));
	resCombo->addItem(QStringLiteral("1080 x 1920 (9:16)"), QSize(1080, 1920));
	resCombo->addItem(QStringLiteral("720 x 1280 (9:16)"), QSize(720, 1280));
	resCombo->addItem(QStringLiteral("1920 x 1080 (16:9)"), QSize(1920, 1080));
	resCombo->addItem(QStringLiteral("1080 x 1080 (1:1)"), QSize(1080, 1080));
	const QSize savedRes(static_cast<int>(portraitCanvasConfig.baseWidth),
			     static_cast<int>(portraitCanvasConfig.baseHeight));
	int resIdx = resCombo->findData(savedRes);
	if (resIdx < 0 && savedRes.width() > 0 && savedRes.height() > 0) {
		resCombo->addItem(QString("%1 x %2").arg(savedRes.width()).arg(savedRes.height()), savedRes);
		resIdx = resCombo->count() - 1;
	}
	resCombo->setCurrentIndex(resIdx >= 0 ? resIdx : 0);
	resCombo->setEnabled(!videoBusyAtOpen);
	videoForm->addRow(QTStr("Basic.PortraitCanvas.Settings.Resolution"), resCombo);

	auto *fitCombo = new QComboBox(videoGroup);
	fitCombo->addItem(QTStr("Basic.PortraitCanvas.ScaleFill"), static_cast<int>(PortraitFitMode::Fill));
	fitCombo->addItem(QTStr("Basic.PortraitCanvas.ScaleFit"), static_cast<int>(PortraitFitMode::Fit));
	fitCombo->setCurrentIndex(fitCombo->findData(static_cast<int>(portraitCanvasConfig.fitMode)));
	videoForm->addRow(QTStr("Basic.PortraitCanvas.Scaling"), fitCombo);

	auto *modeCombo = new QComboBox(videoGroup);
	modeCombo->addItem(QTStr("Basic.PortraitCanvas.ModeMirror"),
			   static_cast<int>(CompanionCompositionMode::Mirror));
	modeCombo->addItem(QTStr("Basic.PortraitCanvas.ModeIndependent"),
			   static_cast<int>(CompanionCompositionMode::IndependentScenes));
	modeCombo->setCurrentIndex(modeCombo->findData(static_cast<int>(portraitCanvasConfig.compositionMode)));
	videoForm->addRow(QTStr("Basic.PortraitCanvas.Mode"), modeCombo);
	root->addWidget(videoGroup);

	/* Section 2: Linked Output Triggers */
	auto *linkGroup = new QGroupBox(QTStr("Basic.PortraitCanvas.Settings.LinkedTriggers"), &dlg);
	auto *linkLayout = new QVBoxLayout(linkGroup);
	auto *recWithStreamCheck = new QCheckBox(QTStr("Basic.PortraitCanvas.RecordWithMainStream"), linkGroup);
	recWithStreamCheck->setChecked(portraitCanvasConfig.recordWithMainStream);
	linkLayout->addWidget(recWithStreamCheck);

	auto *recWithRecCheck = new QCheckBox(QTStr("Basic.PortraitCanvas.RecordWithMainRecord"), linkGroup);
	recWithRecCheck->setChecked(portraitCanvasConfig.recordWithMainRecord);
	linkLayout->addWidget(recWithRecCheck);

	auto *streamWithStreamCheck = new QCheckBox(QTStr("Basic.PortraitCanvas.StreamWithMainStream"), linkGroup);
	streamWithStreamCheck->setChecked(portraitCanvasConfig.streamWithMainStream);
	linkLayout->addWidget(streamWithStreamCheck);

	auto *linkScenesCheck = new QCheckBox(QTStr("Basic.PortraitCanvas.LinkScenesToMain"), linkGroup);
	linkScenesCheck->setChecked(portraitCanvasConfig.linkScenesToMain);
	linkLayout->addWidget(linkScenesCheck);
	root->addWidget(linkGroup);

	/* Section 3: Vertical Recording */
	auto *recGroup = new QGroupBox(QTStr("Basic.PortraitCanvas.Settings.Recording"), &dlg);
	auto *recForm = new QFormLayout(recGroup);

	auto *recEncCombo = new QComboBox(recGroup);
	PopulateCompanionEncoderCombo(recEncCombo, portraitCanvasConfig.recEncoderId);
	recForm->addRow(QTStr("Basic.PortraitCanvas.Settings.Encoder"), recEncCombo);

	auto *recBitrateSpin = new QSpinBox(recGroup);
	recBitrateSpin->setRange(0, 50000);
	recBitrateSpin->setSingleStep(500);
	recBitrateSpin->setSpecialValueText(QTStr("Basic.PortraitCanvas.Settings.InheritMain"));
	recBitrateSpin->setSuffix(QStringLiteral(" Kbps"));
	recBitrateSpin->setValue(static_cast<int>(portraitCanvasConfig.recBitrateKbps));
	recForm->addRow(QTStr("Basic.PortraitCanvas.Settings.Bitrate"), recBitrateSpin);

	auto *recFormatCombo = new QComboBox(recGroup);
	recFormatCombo->addItem(QTStr("Basic.PortraitCanvas.Settings.InheritMain"), QString());
	recFormatCombo->addItem(QStringLiteral("Hybrid MP4 (.mp4)"), QStringLiteral("hybrid_mp4"));
	recFormatCombo->addItem(QStringLiteral("Matroska Video (.mkv)"), QStringLiteral("mkv"));
	recFormatCombo->addItem(QStringLiteral("MPEG-4 (.mp4)"), QStringLiteral("mp4"));
	recFormatCombo->addItem(QStringLiteral("Hybrid MOV (.mov)"), QStringLiteral("hybrid_mov"));
	const int fmtIdx = recFormatCombo->findData(QT_UTF8(portraitCanvasConfig.recFormat.c_str()));
	recFormatCombo->setCurrentIndex(fmtIdx >= 0 ? fmtIdx : 0);
	recForm->addRow(QTStr("Basic.PortraitCanvas.Settings.Format"), recFormatCombo);

	auto *recPathRow = new QHBoxLayout();
	auto *recPathEdit = new QLineEdit(QT_UTF8(portraitCanvasConfig.recPath.c_str()), recGroup);
	recPathEdit->setPlaceholderText(QTStr("Basic.PortraitCanvas.Settings.InheritMainPath"));
	auto *recPathBrowse = new QPushButton(QTStr("Browse"), recGroup);
	connect(recPathBrowse, &QPushButton::clicked, &dlg, [&dlg, recPathEdit]() {
		QString chosen =
			SelectDirectory(&dlg, QTStr("Basic.PortraitCanvas.Settings.SavePath"), recPathEdit->text());
		if (!chosen.isEmpty()) {
			recPathEdit->setText(chosen);
		}
	});
	recPathRow->addWidget(recPathEdit, 1);
	recPathRow->addWidget(recPathBrowse);
	recForm->addRow(QTStr("Basic.PortraitCanvas.Settings.SavePath"), recPathRow);
	root->addWidget(recGroup);

	/* Section 4: Vertical Streaming */
	auto *streamGroup = new QGroupBox(QTStr("Basic.PortraitCanvas.Settings.Streaming"), &dlg);
	auto *streamForm = new QFormLayout(streamGroup);

	auto *streamUrlEdit = new QLineEdit(QT_UTF8(portraitCanvasConfig.streamServerUrl.c_str()), streamGroup);
	streamUrlEdit->setPlaceholderText(QStringLiteral("rtmp://a.rtmp.youtube.com/live2"));
	streamForm->addRow(QTStr("Basic.PortraitCanvas.Settings.StreamServer"), streamUrlEdit);

	auto *streamKeyRow = new QHBoxLayout();
	auto *streamKeyEdit = new QLineEdit(QT_UTF8(portraitCanvasConfig.streamKey.c_str()), streamGroup);
	streamKeyEdit->setEchoMode(QLineEdit::Password);
	auto *streamKeyShowBtn = new QPushButton(QTStr("Show"), streamGroup);
	streamKeyShowBtn->setCheckable(true);
	connect(streamKeyShowBtn, &QPushButton::toggled, &dlg, [streamKeyEdit, streamKeyShowBtn](bool show) {
		streamKeyEdit->setEchoMode(show ? QLineEdit::Normal : QLineEdit::Password);
		streamKeyShowBtn->setText(show ? QTStr("Hide") : QTStr("Show"));
	});
	streamKeyRow->addWidget(streamKeyEdit, 1);
	streamKeyRow->addWidget(streamKeyShowBtn);
	streamForm->addRow(QTStr("Basic.PortraitCanvas.Settings.StreamKey"), streamKeyRow);

	auto *streamEncCombo = new QComboBox(streamGroup);
	PopulateCompanionEncoderCombo(streamEncCombo, portraitCanvasConfig.streamEncoderId);
	streamForm->addRow(QTStr("Basic.PortraitCanvas.Settings.Encoder"), streamEncCombo);

	auto *streamBitrateSpin = new QSpinBox(streamGroup);
	streamBitrateSpin->setRange(500, 50000);
	streamBitrateSpin->setSingleStep(500);
	streamBitrateSpin->setSuffix(QStringLiteral(" Kbps"));
	streamBitrateSpin->setValue(
		static_cast<int>(ClampCompanionBitrateKbps(portraitCanvasConfig.streamBitrateKbps, 6000)));
	streamForm->addRow(QTStr("Basic.PortraitCanvas.Settings.Bitrate"), streamBitrateSpin);

	auto *streamAudioSpin = new QSpinBox(streamGroup);
	streamAudioSpin->setRange(1, 6);
	streamAudioSpin->setValue(static_cast<int>(ClampCompanionAudioTrack(portraitCanvasConfig.streamAudioTrack)));
	streamForm->addRow(QTStr("Basic.PortraitCanvas.Settings.AudioTrack"), streamAudioSpin);
	root->addWidget(streamGroup);

	auto *buttons = new QDialogButtonBox(QDialogButtonBox::Ok | QDialogButtonBox::Cancel, &dlg);
	connect(buttons, &QDialogButtonBox::accepted, &dlg, [&dlg, recPathEdit]() {
		const QString customPath = recPathEdit->text().trimmed();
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

	const bool canApplyResolution = !videoBusyAtOpen && !isVideoBusy();
	const QSize chosenRes = resCombo->currentData().toSize();
	const uint32_t newW = chosenRes.width() > 0 ? AlignEvenCanvasDim(static_cast<uint32_t>(chosenRes.width())) : 0u;
	const uint32_t newH = chosenRes.height() > 0 ? AlignEvenCanvasDim(static_cast<uint32_t>(chosenRes.height()))
						     : 0u;
	const bool resolutionChanged =
		(newW != portraitCanvasConfig.baseWidth || newH != portraitCanvasConfig.baseHeight);

	if (canApplyResolution) {
		portraitCanvasConfig.baseWidth = newW;
		portraitCanvasConfig.baseHeight = newH;
	}
	const CompanionCompositionMode prevMode = portraitCanvasConfig.compositionMode;
	const CompanionCompositionMode newMode = CompanionCompositionModeFromSaved(modeCombo->currentData().toInt());
	portraitCanvasConfig.fitMode = PortraitFitModeFromSaved(fitCombo->currentData().toInt());
	portraitCanvasConfig.compositionMode = newMode;
	portraitCanvasConfig.linkScenesToMain = linkScenesCheck->isChecked();
	portraitCanvasConfig.recordWithMainStream = recWithStreamCheck->isChecked();
	portraitCanvasConfig.recordWithMainRecord = recWithRecCheck->isChecked();
	portraitCanvasConfig.streamWithMainStream = streamWithStreamCheck->isChecked();
	portraitCanvasConfig.recEncoderId = QT_TO_UTF8(recEncCombo->currentData().toString());
	portraitCanvasConfig.recBitrateKbps = static_cast<uint32_t>(recBitrateSpin->value());
	portraitCanvasConfig.recFormat = QT_TO_UTF8(recFormatCombo->currentData().toString());
	portraitCanvasConfig.recPath = QT_TO_UTF8(recPathEdit->text().trimmed());
	portraitCanvasConfig.streamServerUrl = QT_TO_UTF8(streamUrlEdit->text().trimmed());
	portraitCanvasConfig.streamKey = QT_TO_UTF8(streamKeyEdit->text());
	portraitCanvasConfig.streamEncoderId = QT_TO_UTF8(streamEncCombo->currentData().toString());
	portraitCanvasConfig.streamBitrateKbps =
		ClampCompanionBitrateKbps(static_cast<uint32_t>(streamBitrateSpin->value()), 6000);
	portraitCanvasConfig.streamAudioTrack =
		ClampCompanionAudioTrack(static_cast<uint32_t>(streamAudioSpin->value()));

	SavePortraitCanvasConfig();
	if (resolutionChanged && canApplyResolution) {
		SyncPortraitCanvasVideo();
	}
	if (portraitCanvasConfig.enabled) {
		if (newMode == CompanionCompositionMode::IndependentScenes) {
			if (prevMode != newMode) {
				ClearPortraitCanvasMirror();
			}
			EnsurePortraitIndependentScene();
			if (portraitCanvasConfig.linkScenesToMain) {
				OnMainSceneChangedForPortraitCanvas();
			}
		} else {
			portraitSceneSignals.clear();
			portraitActiveSceneOwner = nullptr;
			UpdatePortraitCanvasSource();
		}
	}
	RefreshPortraitScenesList();
	RefreshPortraitSourcesList();
	UpdatePortraitCanvasDockUI();
	if (prevMode != newMode) {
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

void OBSBasic::OnCompanionStreamingStopped(obs_output_t *stoppingOutput, int code, QString last_error)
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

void OBSBasic::OnCompanionRecordingStopped(obs_output_t *stoppingOutput, int code, QString last_error)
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
		portraitSceneSignals.clear();
		portraitCanvas = nullptr;
		UpdatePortraitCanvasDockUI();
		return;
	}
	if (portraitCanvasConfig.enabled) {
		SetPortraitCanvasEnabled(true);
	} else {
		OBSCanvas existing = GetPortraitCanvas();
		if (!existing) {
			existing = FindExistingCompanionCanvas(canvases, portraitSavedCanvasUuid);
		}
		ClearPortraitCanvasMirror();
		portraitSceneSignals.clear();
		if (existing && CountCanvasScenes(existing) > 0) {
			portraitCanvas = OBSGetWeakRef(existing);
			obs_canvas_set_channel(existing, 0, nullptr);
		} else {
			portraitActiveScene = nullptr;
			portraitCanvas = nullptr;
			if (existing) {
				RemoveCanvas(existing);
			}
		}
		RefreshPortraitScenesList();
		RefreshPortraitSourcesList();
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
	if (portraitCanvasConfig.compositionMode == CompanionCompositionMode::IndependentScenes) {
		EnsurePortraitIndependentScene();
	} else {
		UpdatePortraitCanvasSource();
	}
	UpdatePortraitCanvasDockUI();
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

void OBSBasic::UpdatePortraitCanvasDockUI()
{
	const bool deferred = IsPortraitCanvasDeferredByPlugin();
	const bool effectiveEnabled = IsCompanionCanvasEffectivelyEnabled(portraitCanvasConfig, deferred);
	const bool companionRecActive = !deferred && outputHandler && outputHandler->CompanionRecordingActive();
	const bool companionRecLinked = !deferred && outputHandler && outputHandler->CompanionRecordingLinked();
	const bool companionStreamActive = !deferred && outputHandler && outputHandler->CompanionStreamingActive();
	const bool companionStreamLinked = !deferred && outputHandler && outputHandler->CompanionStreamingLinked();
	const bool anyCompanionOutput = companionRecActive || companionStreamActive;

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

	if (portraitRecordButton) {
		QSignalBlocker block(portraitRecordButton);
		portraitRecordButton->setChecked(companionRecActive);
		portraitRecordButton->setEnabled(effectiveEnabled);
		if (portraitCompanionOrientation == CanvasOrientation::Landscape) {
			portraitRecordButton->setText(companionRecActive
							      ? QTStr("Basic.PortraitCanvas.StopLandscapeRecording")
							      : QTStr("Basic.PortraitCanvas.StartLandscapeRecording"));
		} else {
			portraitRecordButton->setText(companionRecActive
							      ? QTStr("Basic.PortraitCanvas.StopRecording")
							      : QTStr("Basic.PortraitCanvas.StartRecording"));
		}
	}
	if (portraitStreamButton) {
		QSignalBlocker block(portraitStreamButton);
		portraitStreamButton->setChecked(companionStreamActive);
		portraitStreamButton->setEnabled(effectiveEnabled);
		if (portraitCompanionOrientation == CanvasOrientation::Landscape) {
			portraitStreamButton->setText(companionStreamActive
							      ? QTStr("Basic.PortraitCanvas.StopLandscapeStreaming")
							      : QTStr("Basic.PortraitCanvas.StartLandscapeStreaming"));
		} else {
			portraitStreamButton->setText(companionStreamActive
							      ? QTStr("Basic.PortraitCanvas.StopStreaming")
							      : QTStr("Basic.PortraitCanvas.StartStreaming"));
		}
	}
	if (portraitSettingsButton) {
		portraitSettingsButton->setEnabled(!deferred);
	}
	if (portraitEnableCheck) {
		QSignalBlocker block(portraitEnableCheck);
		portraitEnableCheck->setChecked(portraitCanvasConfig.enabled);
		portraitEnableCheck->setEnabled(!deferred && !anyCompanionOutput);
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
	if (portraitModeCombo) {
		QSignalBlocker block(portraitModeCombo);
		int idx = portraitModeCombo->findData(static_cast<int>(portraitCanvasConfig.compositionMode));
		if (idx >= 0) {
			portraitModeCombo->setCurrentIndex(idx);
		}
		portraitModeCombo->setEnabled(effectiveEnabled);
	}
	const bool showIndependent = effectiveEnabled && portraitCanvasConfig.compositionMode ==
								 CompanionCompositionMode::IndependentScenes;
	if (portraitMirrorControls) {
		portraitMirrorControls->setVisible(!showIndependent);
	}
	if (portraitIndependentWorkspace) {
		portraitIndependentWorkspace->setVisible(showIndependent);
	}
	if (portraitLinkScenesCheck) {
		QSignalBlocker block(portraitLinkScenesCheck);
		portraitLinkScenesCheck->setChecked(portraitCanvasConfig.linkScenesToMain);
		portraitLinkScenesCheck->setEnabled(showIndependent);
	}
	if (portraitInfoLabel) {
		if (deferred) {
			const QString pluginName =
				QT_UTF8(ConflictingVerticalPluginDisplayName(portraitDeferredPlugin));
			portraitInfoLabel->setText(QTStr("Basic.PortraitCanvas.DeferredStatus").arg(pluginName));
		} else if (!portraitCanvasConfig.enabled) {
			portraitInfoLabel->setText(QTStr("Basic.PortraitCanvas.Inactive"));
		} else {
			OBSCanvas canvas = GetPortraitCanvas();
			portraitInfoLabel->setText(FormatPortraitCanvasStatus(
				canvas, portraitCompanionOrientation, companionRecActive, companionRecLinked,
				companionStreamActive, companionStreamLinked));
		}
	}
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
	QMetaObject::invokeMethod(static_cast<OBSBasic *>(data), &OBSBasic::RefreshPortraitSourcesList,
				  Qt::QueuedConnection);
}

static void PortraitActiveSceneRemoved(void *data, calldata_t *params)
{
	obs_source_t *removed = static_cast<obs_source_t *>(calldata_ptr(params, "source"));
	OBSWeakSource weakRemoved = removed ? OBSGetWeakRef(removed) : OBSWeakSource{};
	QMetaObject::invokeMethod(
		static_cast<OBSBasic *>(data),
		[self = static_cast<OBSBasic *>(data), weakRemoved = std::move(weakRemoved)]() {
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
	if (!scene) {
		portraitActiveScene = nullptr;
		portraitActiveSceneUuid.clear();
		RefreshPortraitScenesList();
		RefreshPortraitSourcesList();
		return;
	}

	obs_source_t *src = obs_scene_get_source(scene);
	portraitActiveScene = src ? OBSGetWeakRef(src) : OBSWeakSource{};
	portraitActiveSceneOwner = src ? OBSSource(src) : nullptr;
	const char *uuid = src ? obs_source_get_uuid(src) : nullptr;
	portraitActiveSceneUuid = (uuid && *uuid) ? std::string(uuid) : std::string();

	if (signal_handler_t *sh = src ? obs_source_get_signal_handler(src) : nullptr) {
		portraitSceneSignals.emplace_back(sh, "remove", PortraitActiveSceneRemoved, this);
		portraitSceneSignals.emplace_back(sh, "item_add", OBSBasic::PortraitSceneItemsChanged, this);
		portraitSceneSignals.emplace_back(sh, "item_remove", OBSBasic::PortraitSceneItemsChanged, this);
		portraitSceneSignals.emplace_back(sh, "reorder", OBSBasic::PortraitSceneItemsChanged, this);
		portraitSceneSignals.emplace_back(sh, "item_visible", OBSBasic::PortraitSceneItemsChanged, this);
		portraitSceneSignals.emplace_back(sh, "item_locked", OBSBasic::PortraitSceneItemsChanged, this);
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
		OBSSceneAutoRelease created = obs_canvas_scene_create(canvas, "Vertical Scene");
		if (created) {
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
		std::vector<std::string> liveUuids;
		liveUuids.reserve(scenes.size());
		for (const OBSScene &s : scenes) {
			const char *u = obs_source_get_uuid(obs_scene_get_source(s));
			if (u && *u) {
				liveUuids.emplace_back(u);
			}
		}
		const std::vector<std::string> ordered = OrderCompanionSceneUuids(portraitSceneOrder, liveUuids);
		if (!ordered.empty()) {
			active = FindCanvasSceneByUuid(canvas, ordered.front());
		}
	}
	if (!active) {
		active = scenes.front();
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

	OBSDataArrayAutoRelease orderArr = obs_data_get_array(obj, "scene_order");
	if (orderArr) {
		const size_t count = obs_data_array_count(orderArr);
		for (size_t i = 0; i < count; ++i) {
			OBSDataAutoRelease item = obs_data_array_item(orderArr, i);
			const char *u = obs_data_get_string(item, "uuid");
			if (u && *u) {
				portraitSceneOrder.emplace_back(u);
			}
		}
	}

	OBSDataArrayAutoRelease linksArr = obs_data_get_array(obj, "scene_links");
	if (linksArr) {
		const size_t count = obs_data_array_count(linksArr);
		for (size_t i = 0; i < count; ++i) {
			OBSDataAutoRelease item = obs_data_array_item(linksArr, i);
			const char *mu = obs_data_get_string(item, "main_uuid");
			const char *vu = obs_data_get_string(item, "vertical_uuid");
			if (mu && *mu && vu && *vu) {
				portraitSceneLinks.SetLink(mu, vu);
			}
		}
	}
}

void OBSBasic::ClearPortraitCanvasCollectionData()
{
	portraitSceneSignals.clear();
	portraitActiveSceneOwner = nullptr;
	portraitActiveScene = nullptr;
	portraitSavedCanvasUuid.clear();
	portraitActiveSceneUuid.clear();
	portraitSceneOrder.clear();
	portraitSceneLinks.Clear();
	if (portraitScenesList) {
		QSignalBlocker block(portraitScenesList);
		portraitScenesList->clear();
	}
	if (portraitSourcesList) {
		QSignalBlocker block(portraitSourcesList);
		portraitSourcesList->clear();
	}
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
		if (portraitRemoveSceneBtn) {
			portraitRemoveSceneBtn->setEnabled(false);
		}
		if (portraitLinkSceneBtn) {
			portraitLinkSceneBtn->setEnabled(false);
		}
		return;
	}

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

	const std::vector<OBSScene> scenes = CollectCanvasScenes(canvas);
	std::map<std::string, OBSScene> byUuid;
	std::vector<std::string> liveUuids;
	liveUuids.reserve(scenes.size());
	for (const OBSScene &s : scenes) {
		const char *u = obs_source_get_uuid(obs_scene_get_source(s));
		if (u && *u) {
			liveUuids.emplace_back(u);
			byUuid[u] = s;
		}
	}

	portraitSceneOrder = OrderCompanionSceneUuids(portraitSceneOrder, liveUuids);

	int activeRow = -1;
	for (std::size_t i = 0; i < portraitSceneOrder.size(); ++i) {
		const std::string &u = portraitSceneOrder[i];
		const auto it = byUuid.find(u);
		if (it == byUuid.end()) {
			continue;
		}
		const char *name = obs_source_get_name(obs_scene_get_source(it->second));
		QString label = QT_UTF8(name ? name : "");
		const std::vector<std::string> linkedMainUuids = portraitSceneLinks.MainScenesLinkedTo(u);
		QString tooltip;
		if (!linkedMainUuids.empty()) {
			QStringList mainNames;
			for (const std::string &mu : linkedMainUuids) {
				const auto mn = mainUuidToName.find(mu);
				if (mn != mainUuidToName.end()) {
					mainNames.push_back(QT_UTF8(mn->second.c_str()));
				}
			}
			if (!mainNames.isEmpty()) {
				label = QStringLiteral("🔗 ") + label;
				tooltip = QTStr("Basic.PortraitCanvas.LinkedToTooltip")
						  .arg(mainNames.join(QStringLiteral(", ")));
			}
		}

		auto *item = new QListWidgetItem(label);
		item->setData(Qt::UserRole, QT_UTF8(u.c_str()));
		if (!tooltip.isEmpty()) {
			item->setToolTip(tooltip);
		}
		portraitScenesList->addItem(item);
		if (u == portraitActiveSceneUuid) {
			activeRow = portraitScenesList->count() - 1;
		}
	}

	if (activeRow >= 0) {
		portraitScenesList->setCurrentRow(activeRow);
	} else if (portraitScenesList->count() > 0) {
		portraitScenesList->setCurrentRow(0);
	}

	if (portraitRemoveSceneBtn) {
		portraitRemoveSceneBtn->setEnabled(portraitScenesList->count() > 1);
	}
	if (portraitLinkSceneBtn) {
		portraitLinkSceneBtn->setEnabled(portraitScenesList->currentItem() != nullptr);
	}
}

void OBSBasic::RefreshPortraitSourcesList()
{
	if (!portraitSourcesList) {
		return;
	}
	const int64_t prevSelectedId = portraitSourcesList->currentItem()
					       ? portraitSourcesList->currentItem()->data(Qt::UserRole).toLongLong()
					       : -1;

	QSignalBlocker block(portraitSourcesList);
	portraitSourcesList->clear();

	OBSScene scene = GetCurrentPortraitScene();
	if (!scene) {
		if (portraitRemoveSourceBtn) {
			portraitRemoveSourceBtn->setEnabled(false);
		}
		if (portraitPropsSourceBtn) {
			portraitPropsSourceBtn->setEnabled(false);
		}
		return;
	}

	struct SourceEntry {
		int64_t id = 0;
		QString name;
		bool visible = true;
		bool locked = false;
	};
	std::vector<SourceEntry> entries;
	obs_scene_enum_items(
		scene,
		[](obs_scene_t *, obs_sceneitem_t *item, void *param) {
			auto *out = static_cast<std::vector<SourceEntry> *>(param);
			obs_source_t *src = obs_sceneitem_get_source(item);
			const char *name = src ? obs_source_get_name(src) : nullptr;
			SourceEntry e;
			e.id = obs_sceneitem_get_id(item);
			e.name = QT_UTF8(name ? name : "");
			e.visible = obs_sceneitem_visible(item);
			e.locked = obs_sceneitem_locked(item);
			out->push_back(std::move(e));
			return true;
		},
		&entries);

	/* OBS renders items bottom-to-top, so display top-most item first. */
	int restoredRow = -1;
	for (auto it = entries.rbegin(); it != entries.rend(); ++it) {
		QString label = it->locked ? (QStringLiteral("🔒 ") + it->name) : it->name;
		auto *rowItem = new QListWidgetItem(label);
		rowItem->setFlags(rowItem->flags() | Qt::ItemIsUserCheckable);
		rowItem->setCheckState(it->visible ? Qt::Checked : Qt::Unchecked);
		rowItem->setData(Qt::UserRole, static_cast<qlonglong>(it->id));
		portraitSourcesList->addItem(rowItem);
		if (it->id == prevSelectedId) {
			restoredRow = portraitSourcesList->count() - 1;
		}
	}

	if (restoredRow >= 0) {
		portraitSourcesList->setCurrentRow(restoredRow);
	} else if (portraitSourcesList->count() > 0) {
		portraitSourcesList->setCurrentRow(0);
	}

	const bool hasSel = portraitSourcesList->currentItem() != nullptr;
	if (portraitRemoveSourceBtn) {
		portraitRemoveSourceBtn->setEnabled(hasSel);
	}
	if (portraitPropsSourceBtn) {
		portraitPropsSourceBtn->setEnabled(hasSel);
	}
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
	portraitSceneOrder.erase(std::remove(portraitSceneOrder.begin(), portraitSceneOrder.end(), targetUuid),
				 portraitSceneOrder.end());

	const bool wasActive = (targetUuid == portraitActiveSceneUuid);
	if (wasActive) {
		portraitSceneSignals.clear();
		portraitActiveSceneOwner = nullptr;
		portraitActiveScene = nullptr;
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
	const std::string prefix = baseName.empty() ? std::string("Source") : baseName;
	{
		OBSSourceAutoRelease existing = obs_get_source_by_name(prefix.c_str());
		if (!existing) {
			return prefix;
		}
	}
	for (std::size_t idx = 2; idx < 10000; ++idx) {
		const std::string candidate = prefix + " " + std::to_string(idx);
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

static obs_sceneitem_t *SelectedPortraitSceneItem(obs_scene_t *scene, QListWidget *list)
{
	if (!scene || !list || !list->currentItem()) {
		return nullptr;
	}
	return obs_scene_find_sceneitem_by_id(scene, list->currentItem()->data(Qt::UserRole).toLongLong());
}

void OBSBasic::ShowAddPortraitSourceMenu(const QPoint &globalPos)
{
	OBSScene scene = GetCurrentPortraitScene();
	if (!scene) {
		return;
	}

	QMenu menu(this);

	/* 1. Add Existing Source (Shared across Main & Vertical without duplicate capture handles) */
	QMenu *existingMenu = menu.addMenu(QTStr("Basic.PortraitCanvas.AddExistingSource"));
	struct ExistingSourceInfo {
		std::string name;
		OBSSource source;
	};
	std::vector<ExistingSourceInfo> existingSources;
	obs_enum_sources(
		[](void *param, obs_source_t *src) {
			const uint32_t caps = obs_source_get_output_flags(src);
			if ((caps & OBS_SOURCE_CAP_DISABLED) != 0) {
				return true;
			}
			if (obs_source_get_type(src) != OBS_SOURCE_TYPE_INPUT) {
				return true;
			}
			const char *n = obs_source_get_name(src);
			if (n && *n) {
				static_cast<std::vector<ExistingSourceInfo> *>(param)->push_back({n, OBSSource(src)});
			}
			return true;
		},
		&existingSources);
	std::sort(existingSources.begin(), existingSources.end(),
		  [](const ExistingSourceInfo &a, const ExistingSourceInfo &b) { return a.name < b.name; });

	if (existingSources.empty()) {
		QAction *emptyAct = existingMenu->addAction(QTStr("Basic.PortraitCanvas.NoExistingSources"));
		emptyAct->setEnabled(false);
	} else {
		for (const ExistingSourceInfo &info : existingSources) {
			existingMenu->addAction(EscapeMenuActionText(info.name), this, [this, src = info.source]() {
				OBSScene cur = GetCurrentPortraitScene();
				if (cur && src && !obs_source_removed(src)) {
					obs_scene_add(cur, src);
					RefreshPortraitSourcesList();
					SaveProject();
				}
			});
		}
	}

	/* 2. Create New Source (Vertical-only overlay, chat/browser, color, image, etc.) */
	QMenu *newMenu = menu.addMenu(QTStr("Basic.PortraitCanvas.CreateNewSource"));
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
		newMenu->addAction(EscapeMenuActionText(t.displayName), this, [this, id = t.id, disp = t.displayName]() {
			OBSScene cur = GetCurrentPortraitScene();
			if (!cur) {
				return;
			}
			std::string suggested = UniqueGlobalSourceName(disp);
			std::string chosenName;
			for (;;) {
				if (!NameDialog::AskForName(this, QTStr("Basic.PortraitCanvas.NewSourceTitle"),
							    QTStr("Basic.PortraitCanvas.NewSourcePrompt"), chosenName,
							    QT_UTF8(suggested.c_str()))) {
					return;
				}
				if (chosenName.empty()) {
					OBSMessageBox::warning(this, QTStr("Basic.PortraitCanvas.NewSourceTitle"),
							       QTStr("NoNameEntered.Text"));
					continue;
				}
				OBSSourceAutoRelease existing = obs_get_source_by_name(chosenName.c_str());
				if (existing) {
					OBSMessageBox::warning(this, QTStr("Basic.PortraitCanvas.NewSourceTitle"),
							       QTStr("NameExists.Text"));
					suggested = UniqueGlobalSourceName(chosenName);
					continue;
				}
				break;
			}
			cur = GetCurrentPortraitScene();
			if (!cur) {
				return;
			}
			OBSSourceAutoRelease created =
				obs_source_create(id.c_str(), chosenName.c_str(), nullptr, nullptr);
			if (!created) {
				return;
			}
			obs_scene_add(cur, created);
			RefreshPortraitSourcesList();
			SaveProject();
			CreatePropertiesWindow(created);
		});
	}

	menu.exec(globalPos);
}

void OBSBasic::RemoveSelectedPortraitSource()
{
	OBSScene scene = GetCurrentPortraitScene();
	obs_sceneitem_t *item = SelectedPortraitSceneItem(scene, portraitSourcesList);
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
	obs_sceneitem_t *item = SelectedPortraitSceneItem(scene, portraitSourcesList);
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
	obs_sceneitem_t *item = SelectedPortraitSceneItem(scene, portraitSourcesList);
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
	obs_sceneitem_t *item = SelectedPortraitSceneItem(scene, portraitSourcesList);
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
	obs_sceneitem_t *item = SelectedPortraitSceneItem(scene, portraitSourcesList);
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
	obs_sceneitem_t *item = SelectedPortraitSceneItem(scene, portraitSourcesList);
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
	obs_sceneitem_t *item = SelectedPortraitSceneItem(scene, portraitSourcesList);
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
	obs_sceneitem_t *item = SelectedPortraitSceneItem(scene, portraitSourcesList);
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
	obs_sceneitem_t *item = SelectedPortraitSceneItem(scene, portraitSourcesList);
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
