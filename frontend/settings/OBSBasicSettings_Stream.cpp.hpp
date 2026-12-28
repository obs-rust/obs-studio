#include "frontend/build/frontend-settings.pch.hpp"

static void setup_ladder_table(QTableWidget *table);

static void add_override_choice(QComboBox *box, const char *text_key, const char *value)
{
	box->addItem(QTStr(text_key), QString::fromUtf8(value));
}

static void select_multitrack_override(QComboBox *box, const char *value)
{
	const QString data = QString::fromUtf8(value ? value : "");
	const int index = box->findData(data);
	box->setCurrentIndex(index >= 0 ? index : 0);
}

static void setup_multitrack_override_combos(Ui::OBSBasicSettingsStream *streamUi)
{
	if (streamUi->multitrackVideoPreset->count() == 0) {
		add_override_choice(streamUi->multitrackVideoPreset,
				    "Basic.Settings.Stream.MultitrackVideoPreset.Service", "");
		add_override_choice(streamUi->multitrackVideoPreset, "Basic.Settings.Stream.MultitrackVideoPreset.p1",
				    "p1");
		add_override_choice(streamUi->multitrackVideoPreset, "Basic.Settings.Stream.MultitrackVideoPreset.p2",
				    "p2");
		add_override_choice(streamUi->multitrackVideoPreset, "Basic.Settings.Stream.MultitrackVideoPreset.p3",
				    "p3");
		add_override_choice(streamUi->multitrackVideoPreset, "Basic.Settings.Stream.MultitrackVideoPreset.p4",
				    "p4");
		add_override_choice(streamUi->multitrackVideoPreset, "Basic.Settings.Stream.MultitrackVideoPreset.p5",
				    "p5");
		add_override_choice(streamUi->multitrackVideoPreset, "Basic.Settings.Stream.MultitrackVideoPreset.p6",
				    "p6");
		add_override_choice(streamUi->multitrackVideoPreset, "Basic.Settings.Stream.MultitrackVideoPreset.p7",
				    "p7");
	}

	if (streamUi->multitrackVideoTune->count() == 0) {
		add_override_choice(streamUi->multitrackVideoTune, "Basic.Settings.Stream.MultitrackVideoTune.Service",
				    "");
		add_override_choice(streamUi->multitrackVideoTune, "Basic.Settings.Stream.MultitrackVideoTune.uhq",
				    "uhq");
		add_override_choice(streamUi->multitrackVideoTune, "Basic.Settings.Stream.MultitrackVideoTune.hq",
				    "hq");
		add_override_choice(streamUi->multitrackVideoTune, "Basic.Settings.Stream.MultitrackVideoTune.ll",
				    "ll");
		add_override_choice(streamUi->multitrackVideoTune, "Basic.Settings.Stream.MultitrackVideoTune.ull",
				    "ull");
	}
}

static const QUuid &CustomServerUUID()
{
	static const QUuid uuid = QUuid::fromString(QT_UTF8("{241da255-70f2-4bbb-bef7-509695bf8e65}"));
	return uuid;
}

struct QCef;
struct QCefCookieManager;

extern QCef *cef;
extern QCefCookieManager *panel_cookies;
extern bool cef_js_avail;

enum class SettingsListOpt : int {
	ShowAll = 1,
	Custom,
	WHIP,
};

enum class Section : int {
	Connect,
	StreamKey,
};

bool OBSBasicSettings::IsCustomService() const
{
	return streamUi->service->currentData().toInt() == (int)SettingsListOpt::Custom;
}

inline bool OBSBasicSettings::IsWHIP() const
{
	return streamUi->service->currentData().toInt() == (int)SettingsListOpt::WHIP;
}

void OBSBasicSettings::InitStreamPage()
{
	BuildStreamPage();

	streamUi->connectAccount2->setVisible(false);
	streamUi->disconnectAccount->setVisible(false);
	streamUi->bandwidthTestEnable->setVisible(false);

	streamUi->twitchAddonDropdown->setVisible(false);
	streamUi->twitchAddonLabel->setVisible(false);

	streamUi->connectedAccountLabel->setVisible(false);
	streamUi->connectedAccountText->setVisible(false);

	int vertSpacing = streamUi->topStreamLayout->verticalSpacing();

	QMargins m = streamUi->topStreamLayout->contentsMargins();
	m.setBottom(vertSpacing / 2);
	streamUi->topStreamLayout->setContentsMargins(m);

	m = streamUi->loginPageLayout->contentsMargins();
	m.setTop(vertSpacing / 2);
	streamUi->loginPageLayout->setContentsMargins(m);

	m = streamUi->streamkeyPageLayout->contentsMargins();
	m.setTop(vertSpacing / 2);
	streamUi->streamkeyPageLayout->setContentsMargins(m);

	LoadServices(false);

	streamUi->twitchAddonDropdown->addItem(QTStr("Basic.Settings.Stream.TTVAddon.None"));
	streamUi->twitchAddonDropdown->addItem(QTStr("Basic.Settings.Stream.TTVAddon.BTTV"));
	streamUi->twitchAddonDropdown->addItem(QTStr("Basic.Settings.Stream.TTVAddon.FFZ"));
	streamUi->twitchAddonDropdown->addItem(QTStr("Basic.Settings.Stream.TTVAddon.Both"));

	connect(streamUi->ignoreRecommended, &QCheckBox::clicked, this, &OBSBasicSettings::DisplayEnforceWarning);
	connect(streamUi->ignoreRecommended, &QCheckBox::toggled, this, &OBSBasicSettings::UpdateResFPSLimits);

	connect(streamUi->enableMultitrackVideo, &QCheckBox::toggled, this, &OBSBasicSettings::UpdateMultitrackVideo);
	connect(streamUi->multitrackVideoMaximumAggregateBitrateAuto, &QCheckBox::toggled, this,
		&OBSBasicSettings::UpdateMultitrackVideo);
	connect(streamUi->multitrackVideoMaximumVideoTracksAuto, &QCheckBox::toggled, this,
		&OBSBasicSettings::UpdateMultitrackVideo);
	connect(streamUi->multitrackVideoConfigOverrideEnable, &QCheckBox::toggled, this,
		&OBSBasicSettings::UpdateMultitrackVideo);
	connect(streamUi->multitrackVideoPreviewLadder, &QPushButton::clicked, this,
		&OBSBasicSettings::PreviewMultitrackVideoLadder);
	connect(streamUi->multitrackVideoMaximumAggregateBitrate, qOverload<int>(&QSpinBox::valueChanged), this,
		&OBSBasicSettings::UpdateMultitrackVideoLadderStale);
	connect(streamUi->multitrackVideoMaximumVideoTracks, qOverload<int>(&QSpinBox::valueChanged), this,
		&OBSBasicSettings::UpdateMultitrackVideoLadderStale);
	connect(streamUi->multitrackVideoAdditionalCanvas, qOverload<int>(&QComboBox::currentIndexChanged), this,
		&OBSBasicSettings::UpdateMultitrackVideoLadderStale);
	connect(streamUi->key, &QLineEdit::textChanged, this, &OBSBasicSettings::UpdateMultitrackVideoLadderStale);
	connect(streamUi->multitrackVideoConfigOverride, &QPlainTextEdit::textChanged, this,
		&OBSBasicSettings::UpdateMultitrackVideoLadderStale);
}

void OBSBasicSettings::LoadStream1Settings()
{
	bool ignoreRecommended = config_get_bool(main->Config(), "Stream1", "IgnoreRecommended");
	int whipSimulcastTotalLayers =
		static_cast<int>(config_get_int(main->Config(), "Stream1", "WHIPSimulcastTotalLayers"));

	obs_service_t *service_obj = main->GetService();
	const char *type = obs_service_get_type(service_obj);
	bool is_rtmp_custom = (strcmp(type, "rtmp_custom") == 0);
	bool is_rtmp_common = (strcmp(type, "rtmp_common") == 0);
	bool is_whip = (strcmp(type, "whip_custom") == 0);

	loading = true;

	OBSDataAutoRelease settings = obs_service_get_settings(service_obj);

	const char *service = obs_data_get_string(settings, "service");
	const char *server = obs_data_get_string(settings, "server");
	const char *key = obs_data_get_string(settings, "key");
	bool use_custom_server = obs_data_get_bool(settings, "using_custom_server");
	protocol = QT_UTF8(obs_service_get_protocol(service_obj));
	const char *bearer_token = obs_data_get_string(settings, "bearer_token");

	if (is_rtmp_custom || is_whip) {
		streamUi->customServer->setText(server);
	}

	if (is_rtmp_custom) {
		streamUi->service->setCurrentIndex(0);
		lastServiceIdx = 0;
		lastCustomServer = streamUi->customServer->text();

		bool use_auth = obs_data_get_bool(settings, "use_auth");
		const char *username = obs_data_get_string(settings, "username");
		const char *password = obs_data_get_string(settings, "password");
		streamUi->authUsername->setText(QT_UTF8(username));
		streamUi->authPw->setText(QT_UTF8(password));
		streamUi->useAuth->setChecked(use_auth);
	} else {
		int idx = streamUi->service->findText(service);
		if (idx == -1) {
			if (service && *service) {
				streamUi->service->insertItem(1, service);
			}
			idx = 1;
		}
		streamUi->service->setCurrentIndex(idx);
		lastServiceIdx = idx;

		bool bw_test = obs_data_get_bool(settings, "bwtest");
		streamUi->bandwidthTestEnable->setChecked(bw_test);

		idx = static_cast<int>(config_get_int(main->Config(), "Twitch", "AddonChoice"));
		streamUi->twitchAddonDropdown->setCurrentIndex(idx);
	}

	streamUi->enableMultitrackVideo->setChecked(
		config_get_bool(main->Config(), "Stream1", "EnableMultitrackVideo"));

	streamUi->multitrackVideoMaximumAggregateBitrateAuto->setChecked(
		config_get_bool(main->Config(), "Stream1", "MultitrackVideoMaximumAggregateBitrateAuto"));
	if (config_has_user_value(main->Config(), "Stream1", "MultitrackVideoMaximumAggregateBitrate")) {
		streamUi->multitrackVideoMaximumAggregateBitrate->setValue(static_cast<int>(
			config_get_int(main->Config(), "Stream1", "MultitrackVideoMaximumAggregateBitrate")));
	}

	streamUi->multitrackVideoMaximumVideoTracksAuto->setChecked(
		config_get_bool(main->Config(), "Stream1", "MultitrackVideoMaximumVideoTracksAuto"));
	if (config_has_user_value(main->Config(), "Stream1", "MultitrackVideoMaximumVideoTracks")) {
		streamUi->multitrackVideoMaximumVideoTracks->setValue(static_cast<int>(
			config_get_int(main->Config(), "Stream1", "MultitrackVideoMaximumVideoTracks")));
	}

	streamUi->multitrackVideoStreamDumpEnable->setChecked(
		config_get_bool(main->Config(), "Stream1", "MultitrackVideoStreamDumpEnabled"));
	streamUi->multitrackVideoDisableBFrames->setChecked(
		config_get_bool(main->Config(), "Stream1", "MultitrackVideoDisableBFrames"));
	streamUi->multitrackVideoDisableLookahead->setChecked(
		config_get_bool(main->Config(), "Stream1", "MultitrackVideoDisableLookahead"));
	setup_multitrack_override_combos(streamUi.get());
	select_multitrack_override(streamUi->multitrackVideoPreset,
				   config_get_string(main->Config(), "Stream1", "MultitrackVideoPreset"));
	select_multitrack_override(streamUi->multitrackVideoTune,
				   config_get_string(main->Config(), "Stream1", "MultitrackVideoTune"));

	streamUi->multitrackVideoConfigOverrideEnable->setChecked(
		config_get_bool(main->Config(), "Stream1", "MultitrackVideoConfigOverrideEnabled"));
	if (config_has_user_value(main->Config(), "Stream1", "MultitrackVideoConfigOverride")) {
		streamUi->multitrackVideoConfigOverride->setPlainText(
			DeserializeConfigText(
				config_get_string(main->Config(), "Stream1", "MultitrackVideoConfigOverride"))
				.c_str());
	}

	streamUi->multitrackVideoAdditionalCanvas->clear();
	streamUi->multitrackVideoAdditionalCanvas->addItem(QTStr("None"));
	for (const auto &canvas : main->GetCanvases()) {
		if (obs_canvas_get_flags(canvas) & EPHEMERAL) {
			continue;
		}

		streamUi->multitrackVideoAdditionalCanvas->addItem(obs_canvas_get_name(canvas),
								   obs_canvas_get_uuid(canvas));
	}

	if (config_has_user_value(main->Config(), "Stream1", "MultitrackExtraCanvas")) {
		/* Currently we only support one canvas, so the value will just be one UUID. */
		const std::string_view uuid = config_get_string(main->Config(), "Stream1", "MultitrackExtraCanvas");
		if (!uuid.empty()) {
			int idx = streamUi->multitrackVideoAdditionalCanvas->findData(uuid.data());
			streamUi->multitrackVideoAdditionalCanvas->setCurrentIndex(idx);
		}
	}

	UpdateServerList();

	if (is_rtmp_common) {
		int idx = -1;
		if (use_custom_server) {
			idx = streamUi->server->findData(CustomServerUUID());
		} else {
			idx = streamUi->server->findData(QString::fromUtf8(server));
		}

		if (idx == -1) {
			if (server && *server) {
				streamUi->server->insertItem(0, server, server);
			}
			idx = 0;
		}
		streamUi->server->setCurrentIndex(idx);
	}

	if (use_custom_server) {
		streamUi->serviceCustomServer->setText(server);
	}

	if (is_whip) {
		streamUi->key->setText(bearer_token);
		streamUi->whipSimulcastGroupBox->show();
	} else {
		streamUi->key->setText(key);
		streamUi->whipSimulcastGroupBox->hide();
	}

	ServiceChanged(true);

	UpdateKeyLink();
	UpdateMoreInfoLink();
	UpdateVodTrackSetting();
	UpdateServiceRecommendations();
	setup_ladder_table(streamUi->multitrackVideoLadder);
	UpdateMultitrackVideo();

	bool streamActive = obs_frontend_streaming_active();
	ui->streamPage->setEnabled(!streamActive);

	streamUi->ignoreRecommended->setChecked(ignoreRecommended);
	streamUi->whipSimulcastTotalLayers->setValue(whipSimulcastTotalLayers);

	loading = false;

	QMetaObject::invokeMethod(this, &OBSBasicSettings::UpdateResFPSLimits, Qt::QueuedConnection);
}

#define SRT_PROTOCOL "srt"
#define RIST_PROTOCOL "rist"

bool OBSBasicSettings::AllowsMultiTrack(const char *protocol_name)
{
	return astrcmpi_n(protocol_name, SRT_PROTOCOL, strlen(SRT_PROTOCOL)) == 0 ||
	       astrcmpi_n(protocol_name, RIST_PROTOCOL, strlen(RIST_PROTOCOL)) == 0;
}

void OBSBasicSettings::SwapMultiTrack(const char *protocol_name)
{
	/* The Output page picks its tracks itself when it is built. */
	if (protocol_name && tabInitState.IsInitialized(SettingsTabPolicy::Tab::Output)) {
		if (AllowsMultiTrack(protocol_name)) {
			outputUi->advStreamTrackWidget->setCurrentWidget(outputUi->streamMultiTracks);
		} else {
			outputUi->advStreamTrackWidget->setCurrentWidget(outputUi->streamSingleTracks);
		}
	}
}

void OBSBasicSettings::SaveStream1Settings()
{
	bool customServer = IsCustomService();
	bool whip = IsWHIP();
	const char *service_id = "rtmp_common";

	if (customServer) {
		service_id = "rtmp_custom";
	} else if (whip) {
		service_id = "whip_custom";
	}

	obs_service_t *oldService = main->GetService();
	OBSDataAutoRelease hotkeyData = obs_hotkeys_save_service(oldService);

	OBSDataAutoRelease settings = obs_data_create();

	if (!customServer && !whip) {
		obs_data_set_string(settings, "service", QT_TO_UTF8(streamUi->service->currentText()));
		obs_data_set_string(settings, "protocol", QT_TO_UTF8(protocol));
		if (streamUi->server->currentData() == CustomServerUUID()) {
			obs_data_set_bool(settings, "using_custom_server", true);

			obs_data_set_string(settings, "server", QT_TO_UTF8(streamUi->serviceCustomServer->text()));
		} else {
			obs_data_set_string(settings, "server", QT_TO_UTF8(streamUi->server->currentData().toString()));
		}
	} else {
		obs_data_set_string(settings, "server", QT_TO_UTF8(streamUi->customServer->text().trimmed()));
		obs_data_set_bool(settings, "use_auth", streamUi->useAuth->isChecked());
		if (streamUi->useAuth->isChecked()) {
			obs_data_set_string(settings, "username", QT_TO_UTF8(streamUi->authUsername->text()));
			obs_data_set_string(settings, "password", QT_TO_UTF8(streamUi->authPw->text()));
		}
	}

	if (!!auth && strcmp(auth->service(), "Twitch") == 0) {
		bool choiceExists = config_has_user_value(main->Config(), "Twitch", "AddonChoice");
		int currentChoice = static_cast<int>(config_get_int(main->Config(), "Twitch", "AddonChoice"));
		int newChoice = streamUi->twitchAddonDropdown->currentIndex();

		config_set_int(main->Config(), "Twitch", "AddonChoice", newChoice);

		if (choiceExists && currentChoice != newChoice) {
			forceAuthReload = true;
		}

		obs_data_set_bool(settings, "bwtest", streamUi->bandwidthTestEnable->isChecked());
	} else {
		obs_data_set_bool(settings, "bwtest", false);
	}

	if (whip) {
		obs_data_set_string(settings, "service", "WHIP");
		obs_data_set_string(settings, "bearer_token", QT_TO_UTF8(streamUi->key->text()));
	} else {
		obs_data_set_string(settings, "key", QT_TO_UTF8(streamUi->key->text()));
	}

	OBSServiceAutoRelease newService = obs_service_create(service_id, "default_service", settings, hotkeyData);

	if (!newService) {
		return;
	}

	main->SetService(newService);
	main->SaveService();
	main->auth = auth;
	if (!!main->auth) {
		main->auth->LoadUI();
		main->SetBroadcastFlowEnabled(main->auth->broadcastFlow());
	} else {
		main->SetBroadcastFlowEnabled(false);
	}

	SaveCheckBox(streamUi->ignoreRecommended, "Stream1", "IgnoreRecommended");

	auto oldWHIPSimulcastTotalLayers = config_get_int(main->Config(), "Stream1", "WHIPSimulcastTotalLayers");
	SaveSpinBox(streamUi->whipSimulcastTotalLayers, "Stream1", "WHIPSimulcastTotalLayers");

	auto oldMultitrackVideoSetting = config_get_bool(main->Config(), "Stream1", "EnableMultitrackVideo");

	if (!IsCustomService()) {
		OBSDataAutoRelease probe_settings = obs_data_create();
		obs_data_set_string(probe_settings, "service", QT_TO_UTF8(streamUi->service->currentText()));
		OBSServiceAutoRelease temp_service =
			obs_service_create_private("rtmp_common", "auto config query service", probe_settings);
		probe_settings = obs_service_get_settings(temp_service);
		auto available = obs_data_has_user_value(probe_settings, "multitrack_video_configuration_url");

		if (available) {
			SaveCheckBox(streamUi->enableMultitrackVideo, "Stream1", "EnableMultitrackVideo");
		} else {
			config_remove_value(main->Config(), "Stream1", "EnableMultitrackVideo");
		}
	} else {
		SaveCheckBox(streamUi->enableMultitrackVideo, "Stream1", "EnableMultitrackVideo");
	}
	SaveCheckBox(streamUi->multitrackVideoMaximumAggregateBitrateAuto, "Stream1",
		     "MultitrackVideoMaximumAggregateBitrateAuto");
	SaveSpinBox(streamUi->multitrackVideoMaximumAggregateBitrate, "Stream1",
		    "MultitrackVideoMaximumAggregateBitrate");
	SaveCheckBox(streamUi->multitrackVideoMaximumVideoTracksAuto, "Stream1",
		     "MultitrackVideoMaximumVideoTracksAuto");
	SaveSpinBox(streamUi->multitrackVideoMaximumVideoTracks, "Stream1", "MultitrackVideoMaximumVideoTracks");
	SaveCheckBox(streamUi->multitrackVideoStreamDumpEnable, "Stream1", "MultitrackVideoStreamDumpEnabled");
	SaveCheckBox(streamUi->multitrackVideoDisableBFrames, "Stream1", "MultitrackVideoDisableBFrames");
	SaveCheckBox(streamUi->multitrackVideoDisableLookahead, "Stream1", "MultitrackVideoDisableLookahead");
	SaveComboData(streamUi->multitrackVideoPreset, "Stream1", "MultitrackVideoPreset");
	SaveComboData(streamUi->multitrackVideoTune, "Stream1", "MultitrackVideoTune");
	SaveCheckBox(streamUi->multitrackVideoConfigOverrideEnable, "Stream1", "MultitrackVideoConfigOverrideEnabled");
	SaveText(streamUi->multitrackVideoConfigOverride, "Stream1", "MultitrackVideoConfigOverride");
	SaveComboData(streamUi->multitrackVideoAdditionalCanvas, "Stream1", "MultitrackExtraCanvas");

	if (oldMultitrackVideoSetting != streamUi->enableMultitrackVideo->isChecked() ||
	    oldWHIPSimulcastTotalLayers != streamUi->whipSimulcastTotalLayers->value()) {
		main->ResetOutputs();
	}

	SwapMultiTrack(QT_TO_UTF8(protocol));
}

void OBSBasicSettings::UpdateMoreInfoLink()
{
	if (IsCustomService() || IsWHIP()) {
		streamUi->moreInfoButton->hide();
		return;
	}

	QString serviceName = streamUi->service->currentText();
	OBSProperties props = obs_get_service_properties("rtmp_common");
	obs_property_t *services = obs_properties_get(props, "service");

	OBSDataAutoRelease settings = obs_data_create();

	obs_data_set_string(settings, "service", QT_TO_UTF8(serviceName));
	obs_property_modified(services, settings);

	const char *more_info_link = obs_data_get_string(settings, "more_info_link");

	if (!more_info_link || (*more_info_link == '\0')) {
		streamUi->moreInfoButton->hide();
	} else {
		streamUi->moreInfoButton->setTargetUrl(QUrl(more_info_link));
		streamUi->moreInfoButton->show();
	}
}

void OBSBasicSettings::UpdateKeyLink()
{
	QString serviceName = streamUi->service->currentText();
	QString customServer = streamUi->customServer->text().trimmed();
	QString streamKeyLink;

	OBSProperties props = obs_get_service_properties("rtmp_common");
	obs_property_t *services = obs_properties_get(props, "service");

	OBSDataAutoRelease settings = obs_data_create();

	obs_data_set_string(settings, "service", QT_TO_UTF8(serviceName));
	obs_property_modified(services, settings);

	streamKeyLink = obs_data_get_string(settings, "stream_key_link");

	if (customServer.contains("fbcdn.net") && IsCustomService()) {
		streamKeyLink = "https://www.facebook.com/live/producer?ref=OBS";
	}

	if (serviceName == "Dacast") {
		streamUi->streamKeyLabel->setText(QTStr("Basic.AutoConfig.StreamPage.EncoderKey"));
		streamUi->streamKeyLabel->setToolTip("");
	} else if (IsWHIP()) {
		streamUi->streamKeyLabel->setText(QTStr("Basic.AutoConfig.StreamPage.BearerToken"));
		streamUi->streamKeyLabel->setToolTip("");
	} else if (!IsCustomService()) {
		streamUi->streamKeyLabel->setText(QTStr("Basic.AutoConfig.StreamPage.StreamKey"));
		streamUi->streamKeyLabel->setToolTip("");
	} else {
		/* add tooltips for stream key, user, password fields */
		QString file = !App()->IsThemeDark() ? ":/res/images/help.svg" : ":/res/images/help_light.svg";
		QString lStr = "<html>%1 <img src='%2' style=' \
				vertical-align: bottom;  \
				' /></html>";

		streamUi->streamKeyLabel->setText(lStr.arg(QTStr("Basic.AutoConfig.StreamPage.StreamKey"), file));
		streamUi->streamKeyLabel->setToolTip(QTStr("Basic.AutoConfig.StreamPage.StreamKey.ToolTip"));

		streamUi->authUsernameLabel->setText(lStr.arg(QTStr("Basic.Settings.Stream.Custom.Username"), file));
		streamUi->authUsernameLabel->setToolTip(QTStr("Basic.Settings.Stream.Custom.Username.ToolTip"));

		streamUi->authPwLabel->setText(lStr.arg(QTStr("Basic.Settings.Stream.Custom.Password"), file));
		streamUi->authPwLabel->setToolTip(QTStr("Basic.Settings.Stream.Custom.Password.ToolTip"));
	}

	if (QString(streamKeyLink).isNull() || QString(streamKeyLink).isEmpty()) {
		streamUi->getStreamKeyButton->hide();
	} else {
		streamUi->getStreamKeyButton->setTargetUrl(QUrl(streamKeyLink));
		streamUi->getStreamKeyButton->show();
	}
}

void OBSBasicSettings::LoadServices(bool showAll)
{
	OBSProperties props = obs_get_service_properties("rtmp_common");

	OBSDataAutoRelease settings = obs_data_create();

	obs_data_set_bool(settings, "show_all", showAll);

	obs_property_t *prop = obs_properties_get(props, "show_all");
	obs_property_modified(prop, settings);

	streamUi->service->blockSignals(true);
	streamUi->service->clear();

	QStringList names;

	obs_property_t *services = obs_properties_get(props, "service");
	size_t services_count = obs_property_list_item_count(services);
	for (size_t i = 0; i < services_count; i++) {
		const char *name = obs_property_list_item_string(services, i);
		names.push_back(name);
	}

	if (showAll) {
		names.sort(Qt::CaseInsensitive);
	}

	for (QString &name : names) {
		streamUi->service->addItem(name);
	}

	if (obs_is_output_protocol_registered("WHIP")) {
		streamUi->service->addItem(QTStr("WHIP"), QVariant((int)SettingsListOpt::WHIP));
	}

	if (!showAll) {
		streamUi->service->addItem(QTStr("Basic.AutoConfig.StreamPage.Service.ShowAll"),
					   QVariant((int)SettingsListOpt::ShowAll));
	}

	streamUi->service->insertItem(0, QTStr("Basic.AutoConfig.StreamPage.Service.Custom"),
				      QVariant((int)SettingsListOpt::Custom));

	if (!lastService.isEmpty()) {
		int idx = streamUi->service->findText(lastService);
		if (idx != -1) {
			streamUi->service->setCurrentIndex(idx);
		}
	}

	streamUi->service->blockSignals(false);
}

static inline bool is_auth_service(const std::string &service)
{
	return Auth::AuthType(service) != Auth::Type::None;
}

static inline bool is_external_oauth(const std::string &service)
{
	return Auth::External(service);
}

static void reset_service_ui_fields(Ui::OBSBasicSettingsStream *streamUi, std::string &service, bool loading)
{
	bool external_oauth = is_external_oauth(service);
	if (external_oauth) {
		streamUi->streamKeyWidget->setVisible(false);
		streamUi->streamKeyLabel->setVisible(false);
		streamUi->connectAccount2->setVisible(true);
		streamUi->useStreamKeyAdv->setVisible(true);
		streamUi->streamStackWidget->setCurrentIndex((int)Section::StreamKey);
	} else if (cef) {
		QString key = streamUi->key->text();
		bool can_auth = is_auth_service(service);
		int page = can_auth && (!loading || key.isEmpty()) ? (int)Section::Connect : (int)Section::StreamKey;

		streamUi->streamStackWidget->setCurrentIndex(page);
		streamUi->streamKeyWidget->setVisible(true);
		streamUi->streamKeyLabel->setVisible(true);
		streamUi->connectAccount2->setVisible(can_auth);
		streamUi->useStreamKeyAdv->setVisible(false);
	} else {
		streamUi->connectAccount2->setVisible(false);
		streamUi->useStreamKeyAdv->setVisible(false);
		streamUi->streamStackWidget->setCurrentIndex((int)Section::StreamKey);
	}

	streamUi->connectedAccountLabel->setVisible(false);
	streamUi->connectedAccountText->setVisible(false);
	streamUi->disconnectAccount->setVisible(false);
}

#ifdef YOUTUBE_ENABLED
static void get_yt_ch_title(Ui::OBSBasicSettingsStream *streamUi)
{
	const char *name = config_get_string(OBSBasic::Get()->Config(), "YouTube", "ChannelName");
	if (name) {
		streamUi->connectedAccountText->setText(name);
	} else {
		// if we still not changed the service page
		if (IsYouTubeService(QT_TO_UTF8(streamUi->service->currentText()))) {
			streamUi->connectedAccountText->setText(QTStr("Auth.LoadingChannel.Error"));
		}
	}
}
#endif

void OBSBasicSettings::UseStreamKeyAdvClicked()
{
	streamUi->streamKeyWidget->setVisible(true);
	streamUi->streamKeyLabel->setVisible(true);
	streamUi->useStreamKeyAdv->setVisible(false);
}

void OBSBasicSettings::ServiceSelected(int idx)
{
	struct Selection {
		OBSBasicSettings *settings;
		int idx;
	} selection{this, idx};

	stream_service_select_ops ops = {};
	ops.param = &selection;
	ops.is_show_all = [](void *param) {
		auto *s = static_cast<Selection *>(param)->settings;
		return s->streamUi->service->currentData().toInt() == (int)SettingsListOpt::ShowAll;
	};
	ops.show_all = [](void *param) {
		auto *s = static_cast<Selection *>(param)->settings;
		s->LoadServices(true);
		s->streamUi->service->showPopup();
	};
	ops.service_changed = [](void *param) {
		auto *sel = static_cast<Selection *>(param);
		sel->settings->UpdateServiceFields(sel->idx);
	};
	ops.mark_changed = [](void *param) {
		auto *s = static_cast<Selection *>(param)->settings;
		if (!s->loading) {
			s->stream1Changed = true;
			s->streamUi->service->setProperty("changed", QVariant(true));
			s->EnableApplyButton(true);
		}
	};
	stream_service_selected(&ops);
}

void OBSBasicSettings::UpdateServiceFields(int idx)
{
	ServiceChanged();

	UpdateMoreInfoLink();
	UpdateServerList();
	UpdateKeyLink();
	UpdateServiceRecommendations();

	UpdateVodTrackSetting();

	protocol = FindProtocol();
	UpdateAdvNetworkGroup();
	UpdateMultitrackVideo();

	if (ServiceSupportsCodecCheck() && UpdateResFPSLimits()) {
		lastServiceIdx = idx;
		if (idx == 0) {
			lastCustomServer = streamUi->customServer->text();
		}
	}

	if (!IsCustomService()) {
		if (tabInitState.IsInitialized(SettingsTabPolicy::Tab::Output)) {
			outputUi->advStreamTrackWidget->setCurrentWidget(outputUi->streamSingleTracks);
		}
	} else {
		SwapMultiTrack(QT_TO_UTF8(protocol));
	}

	if (IsWHIP()) {
		streamUi->whipSimulcastGroupBox->show();
	} else {
		streamUi->whipSimulcastGroupBox->hide();
	}
}

void OBSBasicSettings::CustomServerChanged(const QString &)
{
	UpdateKeyLink();

	protocol = FindProtocol();
	UpdateAdvNetworkGroup();
	UpdateMultitrackVideo();

	if (ServiceSupportsCodecCheck()) {
		lastCustomServer = streamUi->customServer->text();
	}

	SwapMultiTrack(QT_TO_UTF8(protocol));
}

void OBSBasicSettings::ServiceChanged(bool resetFields)
{
	std::string service = streamUi->service->currentText().toStdString();
	bool custom = IsCustomService();
	bool whip = IsWHIP();

	streamUi->disconnectAccount->setVisible(false);
	streamUi->bandwidthTestEnable->setVisible(false);
	streamUi->twitchAddonDropdown->setVisible(false);
	streamUi->twitchAddonLabel->setVisible(false);

	if (resetFields || lastService != service.c_str()) {
		reset_service_ui_fields(streamUi.get(), service, loading);

		streamUi->enableMultitrackVideo->setChecked(
			config_get_bool(main->Config(), "Stream1", "EnableMultitrackVideo"));
		UpdateMultitrackVideo();
	}

	streamUi->useAuth->setVisible(custom);
	streamUi->authUsernameLabel->setVisible(custom);
	streamUi->authUsername->setVisible(custom);
	streamUi->authPwLabel->setVisible(custom);
	streamUi->authPwWidget->setVisible(custom);

	if (custom || whip) {
		streamUi->destinationLayout->insertRow(1, streamUi->serverLabel, streamUi->serverStackedWidget);

		streamUi->serverStackedWidget->setCurrentIndex(1);
		streamUi->serverStackedWidget->setVisible(true);
		streamUi->serverLabel->setVisible(true);
		UseAuthToggled();
	} else {
		streamUi->serverStackedWidget->setCurrentIndex(0);
	}

	auth.reset();

	if (!main->auth) {
		return;
	}

	auto system_auth_service = main->auth->service();
	bool service_check = service.find(system_auth_service) != std::string::npos;
#ifdef YOUTUBE_ENABLED
	service_check = service_check ? service_check
				      : IsYouTubeService(system_auth_service) && IsYouTubeService(service);
#endif
	if (service_check) {
		auth = main->auth;
		OnAuthConnected();
	}
}

QString OBSBasicSettings::FindProtocol()
{
	if (IsCustomService()) {
		if (streamUi->customServer->text().isEmpty()) {
			return QString("RTMP");
		}

		QString server = streamUi->customServer->text();

		if (obs_is_output_protocol_registered("RTMPS") && server.startsWith("rtmps://")) {
			return QString("RTMPS");
		}

		if (server.startsWith("srt://")) {
			return QString("SRT");
		}

		if (server.startsWith("rist://")) {
			return QString("RIST");
		}

	} else {
		OBSProperties props = obs_get_service_properties("rtmp_common");
		obs_property_t *services = obs_properties_get(props, "service");

		OBSDataAutoRelease settings = obs_data_create();

		obs_data_set_string(settings, "service", QT_TO_UTF8(streamUi->service->currentText()));
		obs_property_modified(services, settings);

		const char *protocol_name = obs_data_get_string(settings, "protocol");
		if (protocol_name && *protocol_name) {
			return QT_UTF8(protocol_name);
		}
	}

	return QString("RTMP");
}

void OBSBasicSettings::UpdateServerList()
{
	QString serviceName = streamUi->service->currentText();

	lastService = serviceName;

	OBSProperties props = obs_get_service_properties("rtmp_common");
	obs_property_t *services = obs_properties_get(props, "service");

	OBSDataAutoRelease settings = obs_data_create();

	obs_data_set_string(settings, "service", QT_TO_UTF8(serviceName));
	obs_property_modified(services, settings);

	obs_property_t *servers = obs_properties_get(props, "server");

	streamUi->server->clear();

	size_t servers_count = obs_property_list_item_count(servers);
	for (size_t i = 0; i < servers_count; i++) {
		const char *name = obs_property_list_item_name(servers, i);
		const char *server = obs_property_list_item_string(servers, i);
		streamUi->server->addItem(name, server);
	}

	if (serviceName == "Twitch" || serviceName == "Amazon IVS") {
		streamUi->server->addItem(QTStr("Basic.Settings.Stream.SpecifyCustomServer"), CustomServerUUID());
	}
}

void OBSBasicSettings::ShowKeyClicked()
{
	if (streamUi->key->echoMode() == QLineEdit::Password) {
		streamUi->key->setEchoMode(QLineEdit::Normal);
		streamUi->show->setText(QTStr("Hide"));
	} else {
		streamUi->key->setEchoMode(QLineEdit::Password);
		streamUi->show->setText(QTStr("Show"));
	}
}

void OBSBasicSettings::AuthPwShowClicked()
{
	if (streamUi->authPw->echoMode() == QLineEdit::Password) {
		streamUi->authPw->setEchoMode(QLineEdit::Normal);
		streamUi->authPwShow->setText(QTStr("Hide"));
	} else {
		streamUi->authPw->setEchoMode(QLineEdit::Password);
		streamUi->authPwShow->setText(QTStr("Show"));
	}
}

OBSService OBSBasicSettings::SpawnTempService()
{
	bool custom = IsCustomService();
	bool whip = IsWHIP();
	const char *service_id = "rtmp_common";

	if (custom) {
		service_id = "rtmp_custom";
	} else if (whip) {
		service_id = "whip_custom";
	}

	OBSDataAutoRelease settings = obs_data_create();

	if (!custom && !whip) {
		obs_data_set_string(settings, "service", QT_TO_UTF8(streamUi->service->currentText()));
		obs_data_set_string(settings, "server", QT_TO_UTF8(streamUi->server->currentData().toString()));
	} else {
		obs_data_set_string(settings, "server", QT_TO_UTF8(streamUi->customServer->text().trimmed()));
	}

	if (whip) {
		obs_data_set_string(settings, "bearer_token", QT_TO_UTF8(streamUi->key->text()));
	} else {
		obs_data_set_string(settings, "key", QT_TO_UTF8(streamUi->key->text()));
	}

	OBSServiceAutoRelease newService = obs_service_create(service_id, "temp_service", settings, nullptr);
	return newService.Get();
}

void OBSBasicSettings::OnOAuthStreamKeyConnected()
{
	OAuthStreamKey *a = reinterpret_cast<OAuthStreamKey *>(auth.get());

	if (a) {
		bool validKey = !a->key().empty();

		if (validKey) {
			streamUi->key->setText(QT_UTF8(a->key().c_str()));
		}

		streamUi->streamKeyWidget->setVisible(false);
		streamUi->streamKeyLabel->setVisible(false);
		streamUi->connectAccount2->setVisible(false);
		streamUi->disconnectAccount->setVisible(true);
		streamUi->useStreamKeyAdv->setVisible(false);

		streamUi->connectedAccountLabel->setVisible(false);
		streamUi->connectedAccountText->setVisible(false);

		if (strcmp(a->service(), "Twitch") == 0) {
			streamUi->bandwidthTestEnable->setVisible(true);
			streamUi->twitchAddonLabel->setVisible(true);
			streamUi->twitchAddonDropdown->setVisible(true);
		} else {
			streamUi->bandwidthTestEnable->setChecked(false);
		}
#ifdef YOUTUBE_ENABLED
		if (IsYouTubeService(a->service())) {
			streamUi->key->clear();

			streamUi->connectedAccountLabel->setVisible(true);
			streamUi->connectedAccountText->setVisible(true);

			streamUi->connectedAccountText->setText(QTStr("Auth.LoadingChannel.Title"));

			get_yt_ch_title(streamUi.get());
		}
#endif
	}

	streamUi->streamStackWidget->setCurrentIndex((int)Section::StreamKey);
}

void OBSBasicSettings::OnAuthConnected()
{
	std::string service = streamUi->service->currentText().toStdString();
	Auth::Type type = Auth::AuthType(service);

	if (type == Auth::Type::OAuth_StreamKey || type == Auth::Type::OAuth_LinkedAccount) {
		OnOAuthStreamKeyConnected();
	}

	if (!loading) {
		stream1Changed = true;
		EnableApplyButton(true);
	}
}

void OBSBasicSettings::ConnectAccountClicked()
{
	std::string service = streamUi->service->currentText().toStdString();

	OAuth::DeleteCookies(service);

	auth = OAuthStreamKey::Login(this, service);
	if (!!auth) {
		OnAuthConnected();
#ifdef YOUTUBE_ENABLED
		if (cef_js_avail && IsYouTubeService(service)) {
			if (!main->GetYouTubeAppDock()) {
				main->NewYouTubeAppDock();
			}
			main->GetYouTubeAppDock()->AccountConnected();
		}
#endif

		streamUi->useStreamKeyAdv->setVisible(false);
	}
}

#define DISCONNECT_COMFIRM_TITLE "Basic.AutoConfig.StreamPage.DisconnectAccount.Confirm.Title"
#define DISCONNECT_COMFIRM_TEXT "Basic.AutoConfig.StreamPage.DisconnectAccount.Confirm.Text"

void OBSBasicSettings::DisconnectAccountClicked()
{
	QMessageBox::StandardButton button;

	button = OBSMessageBox::question(this, QTStr(DISCONNECT_COMFIRM_TITLE), QTStr(DISCONNECT_COMFIRM_TEXT));

	if (button == QMessageBox::No) {
		return;
	}

	main->auth.reset();
	auth.reset();
	main->SetBroadcastFlowEnabled(false);

	std::string service = streamUi->service->currentText().toStdString();

#ifdef BROWSER_AVAILABLE
	OAuth::DeleteCookies(service);
#endif

	streamUi->bandwidthTestEnable->setChecked(false);

	reset_service_ui_fields(streamUi.get(), service, loading);

	streamUi->bandwidthTestEnable->setVisible(false);
	streamUi->twitchAddonDropdown->setVisible(false);
	streamUi->twitchAddonLabel->setVisible(false);
	streamUi->key->setText("");

	streamUi->connectedAccountLabel->setVisible(false);
	streamUi->connectedAccountText->setVisible(false);

#ifdef YOUTUBE_ENABLED
	if (cef_js_avail && IsYouTubeService(service)) {
		if (!main->GetYouTubeAppDock()) {
			main->NewYouTubeAppDock();
		}
		main->GetYouTubeAppDock()->AccountDisconnected();
		main->GetYouTubeAppDock()->Update();
	}
#endif
}

void OBSBasicSettings::UseStreamKeyClicked()
{
	streamUi->streamStackWidget->setCurrentIndex((int)Section::StreamKey);
}

void OBSBasicSettings::UseAuthToggled()
{
	if (!IsCustomService()) {
		return;
	}

	bool use_auth = streamUi->useAuth->isChecked();

	streamUi->authUsernameLabel->setVisible(use_auth);
	streamUi->authUsername->setVisible(use_auth);
	streamUi->authPwLabel->setVisible(use_auth);
	streamUi->authPwWidget->setVisible(use_auth);
}

bool OBSBasicSettings::IsCustomServer()
{
	return streamUi->server->currentData() == QVariant{CustomServerUUID()};
}

void OBSBasicSettings::ServerSelected(int /*index*/)
{
	auto server_is_custom = IsCustomServer();

	streamUi->serviceCustomServerLabel->setVisible(server_is_custom);
	streamUi->serviceCustomServer->setVisible(server_is_custom);
}

bool OBSBasicSettings::VodTrackAvailable() const
{
	return CurrentServiceName() == "Twitch" ||
	       (CurrentIsCustomService() &&
		config_get_bool(App()->GetUserConfig(), "General", "EnableCustomServerVodTrack"));
}

/* The VOD track's checkbox of the current output mode, or its saved value
 * while the Output page is not built. */
bool OBSBasicSettings::VodTrackEnabled() const
{
	const bool simple = CurrentIsSimpleOutputMode();
	if (!tabInitState.IsInitialized(SettingsTabPolicy::Tab::Output)) {
		return VodTrackAvailable() &&
		       config_get_bool(main->Config(), simple ? "SimpleOutput" : "AdvOut", "VodTrackEnabled");
	}
	const QCheckBox *checkbox = simple ? simpleVodTrack : vodTrackCheckbox;
	return checkbox && checkbox->isChecked();
}

void OBSBasicSettings::UpdateVodTrackSetting()
{
	/* Its widgets are on the Output page, which calls this when it is built. */
	if (!tabInitState.IsInitialized(SettingsTabPolicy::Tab::Output)) {
		return;
	}

	const bool enableVodTrack = VodTrackAvailable();
	const bool wasEnabled = !!vodTrackCheckbox;

	if (enableVodTrack == wasEnabled) {
		return;
	}

	if (!enableVodTrack) {
		delete vodTrackCheckbox;
		delete vodTrackContainer;
		delete simpleVodTrack;
		return;
	}

	/* -------------------------------------- */
	/* simple output mode vod track widgets   */

	bool simpleAdv = outputUi->simpleOutAdvanced->isChecked();
	bool vodTrackEnabled = config_get_bool(main->Config(), "SimpleOutput", "VodTrackEnabled");

	simpleVodTrack = new QCheckBox(this);
	simpleVodTrack->setText(QTStr("Basic.Settings.Output.Simple.TwitchVodTrack"));
	simpleVodTrack->setVisible(simpleAdv);
	simpleVodTrack->setChecked(vodTrackEnabled);

	int pos;
	outputUi->simpleStreamingLayout->getWidgetPosition(outputUi->simpleOutAdvanced, &pos, nullptr);
	outputUi->simpleStreamingLayout->insertRow(pos + 1, nullptr, simpleVodTrack);

	HookWidget(simpleVodTrack.data(), &QCheckBox::clicked, &OBSBasicSettings::OutputsChanged);
	connect(outputUi->simpleOutAdvanced, &QCheckBox::toggled, simpleVodTrack.data(), &QCheckBox::setVisible);
	connect(simpleVodTrack.data(), &QCheckBox::toggled, this, &OBSBasicSettings::UpdateMultitrackVideoLadderStale);

	/* -------------------------------------- */
	/* advanced output mode vod track widgets */

	vodTrackCheckbox = new QCheckBox(this);
	vodTrackCheckbox->setText(QTStr("Basic.Settings.Output.Adv.TwitchVodTrack"));
	vodTrackCheckbox->setLayoutDirection(Qt::RightToLeft);

	vodTrackContainer = new QWidget(this);
	QHBoxLayout *vodTrackLayout = new QHBoxLayout();
	for (int i = 0; i < MAX_AUDIO_MIXES; i++) {
		vodTrack[i] = new QRadioButton(QString::number(i + 1));
		vodTrackLayout->addWidget(vodTrack[i]);

		HookWidget(vodTrack[i].data(), &QRadioButton::clicked, &OBSBasicSettings::OutputsChanged);
	}

	HookWidget(vodTrackCheckbox.data(), &QCheckBox::clicked, &OBSBasicSettings::OutputsChanged);
	connect(vodTrackCheckbox.data(), &QCheckBox::toggled, this,
		&OBSBasicSettings::UpdateMultitrackVideoLadderStale);

	vodTrackLayout->addStretch();
	vodTrackLayout->setContentsMargins(0, 0, 0, 0);

	vodTrackContainer->setLayout(vodTrackLayout);

	outputUi->advOutTopLayout->insertRow(2, vodTrackCheckbox, vodTrackContainer);

	vodTrackEnabled = config_get_bool(main->Config(), "AdvOut", "VodTrackEnabled");
	vodTrackCheckbox->setChecked(vodTrackEnabled);
	vodTrackContainer->setEnabled(vodTrackEnabled);

	connect(vodTrackCheckbox, &QCheckBox::clicked, vodTrackContainer, &QWidget::setEnabled);

	int trackIndex = static_cast<int>(config_get_int(main->Config(), "AdvOut", "VodTrackIndex"));
	for (int i = 0; i < MAX_AUDIO_MIXES; i++) {
		vodTrack[i]->setChecked((i + 1) == trackIndex);
	}
}

OBSService OBSBasicSettings::GetStream1Service()
{
	return stream1Changed ? SpawnTempService() : OBSService(main->GetService());
}

void OBSBasicSettings::UpdateServiceRecommendations()
{
	bool customServer = IsCustomService();
	streamUi->ignoreRecommended->setVisible(!customServer);
	streamUi->enforceSettingsLabel->setVisible(!customServer);

	OBSService service = GetStream1Service();

	int vbitrate, abitrate;
	BPtr<obs_service_resolution> res_list;
	size_t res_count;
	int fps;

	obs_service_get_max_bitrate(service, &vbitrate, &abitrate);
	obs_service_get_supported_resolutions(service, &res_list, &res_count);
	obs_service_get_max_fps(service, &fps);

	QString text;

#define ENFORCE_TEXT(x) QTStr("Basic.Settings.Stream.Recommended." x)
	if (vbitrate) {
		text += ENFORCE_TEXT("MaxVideoBitrate").arg(QString::number(vbitrate));
	}
	if (abitrate) {
		if (!text.isEmpty()) {
			text += "<br>";
		}
		text += ENFORCE_TEXT("MaxAudioBitrate").arg(QString::number(abitrate));
	}
	if (res_count) {
		if (!text.isEmpty()) {
			text += "<br>";
		}

		obs_service_resolution best_res = {};
		int best_res_pixels = 0;

		for (size_t i = 0; i < res_count; i++) {
			obs_service_resolution res = res_list[i];
			int res_pixels = res.cx + res.cy;
			if (res_pixels > best_res_pixels) {
				best_res = res;
				best_res_pixels = res_pixels;
			}
		}

		QString res_str = QString("%1x%2").arg(QString::number(best_res.cx), QString::number(best_res.cy));
		text += ENFORCE_TEXT("MaxResolution").arg(res_str);
	}
	if (fps) {
		if (!text.isEmpty()) {
			text += "<br>";
		}

		text += ENFORCE_TEXT("MaxFPS").arg(QString::number(fps));
	}
#undef ENFORCE_TEXT

#ifdef YOUTUBE_ENABLED
	if (IsYouTubeService(QT_TO_UTF8(streamUi->service->currentText()))) {
		if (!text.isEmpty()) {
			text += "<br><br>";
		}

		text += "<a href=\"https://www.youtube.com/t/terms\">"
			"YouTube Terms of Service</a><br>"
			"<a href=\"http://www.google.com/policies/privacy\">"
			"Google Privacy Policy</a><br>"
			"<a href=\"https://security.google.com/settings/security/permissions\">"
			"Google Third-Party Permissions</a>";
	}
#endif
	streamUi->enforceSettingsLabel->setText(text);
}

void OBSBasicSettings::DisplayEnforceWarning(bool checked)
{
	if (IsCustomService()) {
		return;
	}

	if (!checked) {
		SimpleRecordingEncoderChanged();
		return;
	}

	QMessageBox::StandardButton button;

#define ENFORCE_WARNING(x) QTStr("Basic.Settings.Stream.IgnoreRecommended.Warn." x)

	button = OBSMessageBox::question(this, ENFORCE_WARNING("Title"), ENFORCE_WARNING("Text"));
#undef ENFORCE_WARNING

	if (button == QMessageBox::No) {
		QMetaObject::invokeMethod(streamUi->ignoreRecommended, &QCheckBox::setChecked, Qt::QueuedConnection,
					  false);
		return;
	}

	SimpleRecordingEncoderChanged();
}

bool OBSBasicSettings::ResFPSValid(obs_service_resolution *res_list, size_t res_count, int max_fps)
{
	if (!res_count && !max_fps) {
		return true;
	}

	if (res_count) {
		QString res = ui->outputResolution->currentText();
		bool found_res = false;

		int cx, cy;
		if (sscanf(QT_TO_UTF8(res), "%dx%d", &cx, &cy) != 2) {
			return false;
		}

		for (size_t i = 0; i < res_count; i++) {
			if (res_list[i].cx == cx && res_list[i].cy == cy) {
				found_res = true;
				break;
			}
		}

		if (!found_res) {
			return false;
		}
	}

	if (max_fps) {
		int fpsType = ui->fpsType->currentIndex();
		if (fpsType != 0) {
			return false;
		}

		std::string fps_str = ui->fpsCommon->currentText().toStdString();
		float fps;
		sscanf(fps_str.c_str(), "%f", &fps);
		if (fps > (float)max_fps) {
			return false;
		}
	}

	return true;
}

extern void set_closest_res(int &cx, int &cy, struct obs_service_resolution *res_list, size_t count);

/* Checks for and updates the resolution and FPS limits of a service, if any.
 *
 * If the service has a resolution and/or FPS limit, this will enforce those
 * limitations in the UI itself, preventing the user from selecting a
 * resolution or FPS that's not supported.
 *
 * This is an unpleasant thing to have to do to users, but there is no other
 * way to ensure that a service's restricted resolution/framerate values are
 * properly enforced, otherwise users will just be confused when things aren't
 * working correctly. The user can turn it off if they're partner (or if they
 * want to risk getting in trouble with their service) by selecting the "Ignore
 * recommended settings" option in the stream section of settings.
 *
 * This only affects services that have a resolution and/or framerate limit, of
 * which as of this writing, and hopefully for the foreseeable future, there is
 * only one.
 */
bool OBSBasicSettings::UpdateResFPSLimits()
{
	if (loading) {
		return false;
	}

	const bool streamInitialized = tabInitState.IsInitialized(SettingsTabPolicy::Tab::Stream);
	int idx = streamInitialized ? streamUi->service->currentIndex() : 0;
	if (streamInitialized && idx == -1) {
		return false;
	}

	bool ignoreRecommended = CurrentIgnoreRecommended();
	BPtr<obs_service_resolution> res_list;
	size_t res_count = 0;
	int max_fps = 0;

	if (!CurrentIsCustomService() && !ignoreRecommended) {
		OBSService service = GetStream1Service();
		if (service) {
			obs_service_get_supported_resolutions(service, &res_list, &res_count);
			obs_service_get_max_fps(service, &max_fps);
		}
	}

	if (!tabInitState.IsInitialized(SettingsTabPolicy::Tab::Video)) {
		if (!res_count && !max_fps && ui->outputResolution->isEditable()) {
			return true;
		}
		EnsurePageInitialized(Pages::VIDEO);
	}

	/* ------------------------------------ */
	/* Check for enforced res/FPS           */

	QString res = ui->outputResolution->currentText();
	QString fps_str;
	int cx = 0, cy = 0;
	double max_fpsd = (double)max_fps;
	int closest_fps_index = -1;
	double fpsd;

	sscanf(QT_TO_UTF8(res), "%dx%d", &cx, &cy);

	if (res_count) {
		set_closest_res(cx, cy, res_list, res_count);
	}

	if (max_fps) {
		int fpsType = ui->fpsType->currentIndex();

		if (fpsType == 1) { //Integer
			fpsd = (double)ui->fpsInteger->value();
		} else if (fpsType == 2) { //Fractional
			fpsd = (double)ui->fpsNumerator->value() / (double)ui->fpsDenominator->value();
		} else { //Common
			sscanf(QT_TO_UTF8(ui->fpsCommon->currentText()), "%lf", &fpsd);
		}

		double closest_diff = 1000000000000.0;

		for (int i = 0; i < ui->fpsCommon->count(); i++) {
			double com_fpsd;
			sscanf(QT_TO_UTF8(ui->fpsCommon->itemText(i)), "%lf", &com_fpsd);

			if (com_fpsd > max_fpsd) {
				continue;
			}

			double diff = fabs(com_fpsd - fpsd);
			if (diff < closest_diff) {
				closest_diff = diff;
				closest_fps_index = i;
				fps_str = ui->fpsCommon->itemText(i);
			}
		}
	}

	QString res_str = QString("%1x%2").arg(QString::number(cx), QString::number(cy));

	/* ------------------------------------ */
	/* Display message box if res/FPS bad   */

	bool valid = ResFPSValid(res_list, res_count, max_fps);

	if (!valid) {
		if (!streamInitialized) {
			EnsurePageInitialized(Pages::STREAM);
		}

		/* if the user was already on facebook with an incompatible
		 * resolution, assume it's an upgrade */
		if (lastServiceIdx == -1 && lastIgnoreRecommended == -1) {
			streamUi->ignoreRecommended->setChecked(true);
			streamUi->ignoreRecommended->setProperty("changed", true);
			stream1Changed = true;
			EnableApplyButton(true);
			return UpdateResFPSLimits();
		}

		QMessageBox::StandardButton button;

#define WARNING_VAL(x) QTStr("Basic.Settings.Output.Warn.EnforceResolutionFPS." x)

		QString str;
		if (res_count) {
			str += WARNING_VAL("Resolution").arg(res_str);
		}
		if (max_fps) {
			if (!str.isEmpty()) {
				str += "\n";
			}
			str += WARNING_VAL("FPS").arg(fps_str);
		}

		button = OBSMessageBox::question(this, WARNING_VAL("Title"), WARNING_VAL("Msg").arg(str));
#undef WARNING_VAL

		if (button == QMessageBox::No) {
			if (idx != lastServiceIdx) {
				QMetaObject::invokeMethod(streamUi->service, &QComboBox::setCurrentIndex,
							  Qt::QueuedConnection, lastServiceIdx);
			} else {
				QMetaObject::invokeMethod(streamUi->ignoreRecommended, &QCheckBox::setChecked,
							  Qt::QueuedConnection, true);
			}
			return false;
		}
	}

	/* ------------------------------------ */
	/* Update widgets/values if switching   */
	/* to/from enforced resolution/FPS      */

	ui->outputResolution->blockSignals(true);
	if (res_count) {
		ui->outputResolution->clear();
		ui->outputResolution->setEditable(false);
		HookWidget(ui->outputResolution, &QComboBox::currentIndexChanged,
			   &OBSBasicSettings::VideoChangedResolution);

		int new_res_index = -1;

		for (size_t i = 0; i < res_count; i++) {
			obs_service_resolution val = res_list[i];
			QString str = QString("%1x%2").arg(QString::number(val.cx), QString::number(val.cy));
			ui->outputResolution->addItem(str);

			if (val.cx == cx && val.cy == cy) {
				new_res_index = (int)i;
			}
		}

		ui->outputResolution->setCurrentIndex(new_res_index);
		if (!valid) {
			ui->outputResolution->setProperty("changed", true);
			videoChanged = true;
			EnableApplyButton(true);
		}
	} else {
		QString baseRes = ui->baseResolution->currentText();
		int baseCX, baseCY;
		sscanf(QT_TO_UTF8(baseRes), "%dx%d", &baseCX, &baseCY);

		if (!ui->outputResolution->isEditable()) {
			RecreateOutputResolutionWidget();
			ui->outputResolution->blockSignals(true);
			ResetDownscales((uint32_t)baseCX, (uint32_t)baseCY, true);
			ui->outputResolution->setCurrentText(res);
		}
	}
	ui->outputResolution->blockSignals(false);

	if (max_fps) {
		for (int i = 0; i < ui->fpsCommon->count(); i++) {
			double com_fpsd;
			sscanf(QT_TO_UTF8(ui->fpsCommon->itemText(i)), "%lf", &com_fpsd);

			if (com_fpsd > max_fpsd) {
				SetComboItemEnabled(ui->fpsCommon, i, false);
				continue;
			}
		}

		ui->fpsType->setCurrentIndex(0);
		ui->fpsCommon->setCurrentIndex(closest_fps_index);
		if (!valid) {
			ui->fpsType->setProperty("changed", true);
			ui->fpsCommon->setProperty("changed", true);
			videoChanged = true;
			EnableApplyButton(true);
		}
	} else {
		for (int i = 0; i < ui->fpsCommon->count(); i++) {
			SetComboItemEnabled(ui->fpsCommon, i, true);
		}
	}

	SetComboItemEnabled(ui->fpsType, 1, !max_fps);
	SetComboItemEnabled(ui->fpsType, 2, !max_fps);

	/* ------------------------------------ */

	lastIgnoreRecommended = (int)ignoreRecommended;

	return true;
}

static bool service_supports_codec(const char **codecs, const char *codec)
{
	if (!codecs) {
		return true;
	}

	while (*codecs) {
		if (strcmp(*codecs, codec) == 0) {
			return true;
		}
		codecs++;
	}

	return false;
}

extern bool EncoderAvailable(const char *encoder);
extern const char *get_simple_output_encoder(const char *name);

static inline bool service_supports_encoder(const char **codecs, const char *encoder)
{
	if (!EncoderAvailable(encoder)) {
		return false;
	}

	const char *codec = obs_get_encoder_codec(encoder);
	return service_supports_codec(codecs, codec);
}

static bool settings_return_first_id(void *data, const char *id)
{
	const char **output = (const char **)data;

	*output = id;
	return false;
}

bool OBSBasicSettings::ServiceAndVCodecCompatible()
{
	bool simple = (outputUi->outputMode->currentIndex() == 0);
	bool ret;

	const char *codec;

	if (simple) {
		QString encoder = outputUi->simpleOutStrEncoder->currentData().toString();
		const char *id = get_simple_output_encoder(QT_TO_UTF8(encoder));
		codec = obs_get_encoder_codec(id);
	} else {
		QString encoder = outputUi->advOutEncoder->currentData().toString();
		codec = obs_get_encoder_codec(QT_TO_UTF8(encoder));
	}

	OBSService service = SpawnTempService();
	const char **codecs = obs_service_get_supported_video_codecs(service);

	if (!codecs || IsCustomService()) {
		const char *output = nullptr;
		char **output_codecs;

		obs_enum_output_types_with_protocol(QT_TO_UTF8(protocol), &output, settings_return_first_id);

		output_codecs = strlist_split(obs_get_output_supported_video_codecs(output), ';', false);

		ret = service_supports_codec((const char **)output_codecs, codec);

		strlist_free(output_codecs);
	} else {
		ret = service_supports_codec(codecs, codec);
	}

	return ret;
}

bool OBSBasicSettings::ServiceAndACodecCompatible()
{
	bool simple = (outputUi->outputMode->currentIndex() == 0);
	bool ret;

	QString codec;

	if (simple) {
		codec = outputUi->simpleOutStrAEncoder->currentData().toString();
	} else {
		QString encoder = outputUi->advOutAEncoder->currentData().toString();
		codec = obs_get_encoder_codec(QT_TO_UTF8(encoder));
	}

	OBSService service = SpawnTempService();
	const char **codecs = obs_service_get_supported_audio_codecs(service);

	if (!codecs || IsCustomService()) {
		const char *output = nullptr;
		char **output_codecs;

		obs_enum_output_types_with_protocol(QT_TO_UTF8(protocol), &output, settings_return_first_id);
		output_codecs = strlist_split(obs_get_output_supported_audio_codecs(output), ';', false);

		ret = service_supports_codec((const char **)output_codecs, QT_TO_UTF8(codec));

		strlist_free(output_codecs);
	} else {
		ret = service_supports_codec(codecs, QT_TO_UTF8(codec));
	}

	return ret;
}

/* we really need a way to find fallbacks in a less hardcoded way. maybe. */
static QString get_adv_fallback(const QString &enc)
{
	return QT_UTF8(adv_video_encoder_fallback(QT_TO_UTF8(enc)));
}

static QString get_adv_audio_fallback(const QString &enc)
{
	const char *codec = obs_get_encoder_codec(QT_TO_UTF8(enc));

	if (codec && strcmp(codec, "aac") == 0) {
		return "ffmpeg_opus";
	}

	QString aac_default = "ffmpeg_aac";
	if (EncoderAvailable("CoreAudio_AAC")) {
		aac_default = "CoreAudio_AAC";
	} else if (EncoderAvailable("libfdk_aac")) {
		aac_default = "libfdk_aac";
	}

	return aac_default;
}

static QString get_simple_fallback(const QString &enc)
{
	if (enc == SIMPLE_ENCODER_NVENC_HEVC || enc == SIMPLE_ENCODER_NVENC_AV1) {
		return SIMPLE_ENCODER_NVENC;
	}
	if (enc == SIMPLE_ENCODER_AMD_HEVC || enc == SIMPLE_ENCODER_AMD_AV1) {
		return SIMPLE_ENCODER_AMD;
	}
	if (enc == SIMPLE_ENCODER_APPLE_HEVC) {
		return SIMPLE_ENCODER_APPLE_H264;
	}
	if (enc == SIMPLE_ENCODER_QSV_AV1) {
		return SIMPLE_ENCODER_QSV;
	}
	return SIMPLE_ENCODER_X264;
}

bool OBSBasicSettings::ServiceSupportsCodecCheck()
{
	if (loading) {
		return false;
	}

	EnsurePageInitialized(Pages::OUTPUT);

	bool vcodec_compat = ServiceAndVCodecCompatible();
	bool acodec_compat = ServiceAndACodecCompatible();

	if (vcodec_compat && acodec_compat) {
		if (lastServiceIdx != streamUi->service->currentIndex() || IsCustomService()) {
			ResetEncoders(true);
		}
		return true;
	}

	QString service = streamUi->service->currentText();
	QString cur_video_name;
	QString fb_video_name;
	QString cur_audio_name;
	QString fb_audio_name;
	bool simple = (outputUi->outputMode->currentIndex() == 0);

	/* ------------------------------------------------- */
	/* get current codec                                 */

	if (simple) {
		QString cur_enc = outputUi->simpleOutStrEncoder->currentData().toString();
		QString fb_enc = get_simple_fallback(cur_enc);

		int cur_idx = outputUi->simpleOutStrEncoder->findData(cur_enc);
		int fb_idx = outputUi->simpleOutStrEncoder->findData(fb_enc);

		cur_video_name = outputUi->simpleOutStrEncoder->itemText(cur_idx);
		fb_video_name = outputUi->simpleOutStrEncoder->itemText(fb_idx);

		cur_enc = outputUi->simpleOutStrAEncoder->currentData().toString();
		fb_enc = (cur_enc == "opus") ? "aac" : "opus";

		cur_audio_name =
			outputUi->simpleOutStrAEncoder->itemText(outputUi->simpleOutStrAEncoder->findData(cur_enc));
		fb_audio_name = (cur_enc == "opus") ? QTStr("Basic.Settings.Output.Simple.Codec.AAC")
						    : QTStr("Basic.Settings.Output.Simple.Codec.Opus");
	} else {
		QString cur_enc = outputUi->advOutEncoder->currentData().toString();
		QString fb_enc = get_adv_fallback(cur_enc);

		cur_video_name = obs_encoder_get_display_name(QT_TO_UTF8(cur_enc));
		fb_video_name = obs_encoder_get_display_name(QT_TO_UTF8(fb_enc));

		cur_enc = outputUi->advOutAEncoder->currentData().toString();
		fb_enc = get_adv_audio_fallback(cur_enc);

		cur_audio_name = obs_encoder_get_display_name(QT_TO_UTF8(cur_enc));
		fb_audio_name = obs_encoder_get_display_name(QT_TO_UTF8(fb_enc));
	}

#define WARNING_VAL(x) QTStr("Basic.Settings.Output.Warn.ServiceCodecCompatibility." x)

	QString msg = WARNING_VAL("Msg").arg(service, vcodec_compat ? cur_audio_name : cur_video_name,
					     vcodec_compat ? fb_audio_name : fb_video_name);
	if (!vcodec_compat && !acodec_compat) {
		msg = WARNING_VAL("Msg2").arg(service, cur_video_name, cur_audio_name, fb_video_name, fb_audio_name);
	}

	auto button = OBSMessageBox::question(this, WARNING_VAL("Title"), msg);
#undef WARNING_VAL

	if (button == QMessageBox::No) {
		if (lastServiceIdx == 0 && lastServiceIdx == streamUi->service->currentIndex()) {
			QMetaObject::invokeMethod(streamUi->customServer, &QLineEdit::setText, Qt::QueuedConnection,
						  lastCustomServer);
		} else {
			QMetaObject::invokeMethod(streamUi->service, &QComboBox::setCurrentIndex, Qt::QueuedConnection,
						  lastServiceIdx);
		}
		return false;
	}

	ResetEncoders(true);
	return true;
}

#define TEXT_USE_STREAM_ENC QTStr("Basic.Settings.Output.Adv.Recording.UseStreamEncoder")

void OBSBasicSettings::ResetEncoders(bool streamOnly)
{
	QString lastAdvVideoEnc = outputUi->advOutEncoder->currentData().toString();
	QString lastVideoEnc = outputUi->simpleOutStrEncoder->currentData().toString();
	QString lastAdvAudioEnc = outputUi->advOutAEncoder->currentData().toString();
	QString lastAudioEnc = outputUi->simpleOutStrAEncoder->currentData().toString();
	const bool streamInitialized = tabInitState.IsInitialized(SettingsTabPolicy::Tab::Stream);
	OBSService service = streamInitialized ? SpawnTempService() : OBSService(main->GetService());
	const bool customService = CurrentIsCustomService();
	const QString currentProtocol = CurrentProtocol();
	const char **vcodecs = obs_service_get_supported_video_codecs(service);
	const char **acodecs = obs_service_get_supported_audio_codecs(service);
	const char *type;
	BPtr<char *> output_vcodecs;
	BPtr<char *> output_acodecs;
	size_t idx = 0;

	if (!vcodecs || customService) {
		const char *output = nullptr;

		obs_enum_output_types_with_protocol(QT_TO_UTF8(currentProtocol), &output, settings_return_first_id);
		output_vcodecs = strlist_split(obs_get_output_supported_video_codecs(output), ';', false);
		vcodecs = (const char **)output_vcodecs.Get();
	}

	if (!acodecs || customService) {
		const char *output = nullptr;

		obs_enum_output_types_with_protocol(QT_TO_UTF8(currentProtocol), &output, settings_return_first_id);
		output_acodecs = strlist_split(obs_get_output_supported_audio_codecs(output), ';', false);
		acodecs = (const char **)output_acodecs.Get();
	}

	QSignalBlocker s1(outputUi->simpleOutStrEncoder);
	QSignalBlocker s2(outputUi->advOutEncoder);
	QSignalBlocker s3(outputUi->simpleOutStrAEncoder);
	QSignalBlocker s4(outputUi->advOutAEncoder);

	/* ------------------------------------------------- */
	/* clear encoder lists                               */

	outputUi->simpleOutStrEncoder->clear();
	outputUi->advOutEncoder->clear();
	outputUi->simpleOutStrAEncoder->clear();
	outputUi->advOutAEncoder->clear();

	if (!streamOnly) {
		outputUi->advOutRecEncoder->clear();
		outputUi->advOutRecAEncoder->clear();
	}

	/* ------------------------------------------------- */
	/* load advanced stream/recording encoders           */

	while (obs_enum_encoder_types(idx++, &type)) {
		const char *name = obs_encoder_get_display_name(type);
		const char *codec = obs_get_encoder_codec(type);
		uint32_t caps = obs_get_encoder_caps(type);

		QString qName = QT_UTF8(name);
		QString qType = QT_UTF8(type);

		if (obs_get_encoder_type(type) == OBS_ENCODER_VIDEO) {
			if ((caps & ENCODER_HIDE_FLAGS) != 0) {
				continue;
			}

			if (service_supports_codec(vcodecs, codec)) {
				outputUi->advOutEncoder->addItem(qName, qType);
			}
			if (!streamOnly) {
				outputUi->advOutRecEncoder->addItem(qName, qType);
			}
		}

		if (obs_get_encoder_type(type) == OBS_ENCODER_AUDIO) {
			if (service_supports_codec(acodecs, codec)) {
				outputUi->advOutAEncoder->addItem(qName, qType);
			}
			if (!streamOnly) {
				outputUi->advOutRecAEncoder->addItem(qName, qType);
			}
		}
	}

	outputUi->advOutEncoder->model()->sort(0);
	outputUi->advOutAEncoder->model()->sort(0);

	if (!streamOnly) {
		outputUi->advOutRecEncoder->model()->sort(0);
		outputUi->advOutRecEncoder->insertItem(0, TEXT_USE_STREAM_ENC, "none");
		outputUi->advOutRecAEncoder->model()->sort(0);
		outputUi->advOutRecAEncoder->insertItem(0, TEXT_USE_STREAM_ENC, "none");
	}

	/* ------------------------------------------------- */
	/* load simple stream encoders                       */

#define ENCODER_STR(str) QTStr("Basic.Settings.Output.Simple.Encoder." str)

	outputUi->simpleOutStrEncoder->addItem(ENCODER_STR("Software"), QString(SIMPLE_ENCODER_X264));
	if (PlatformSupportsSimpleQsvEncoders()) {
		if (service_supports_encoder(vcodecs, "obs_qsv11")) {
			outputUi->simpleOutStrEncoder->addItem(ENCODER_STR("Hardware.QSV.H264"),
							       QString(SIMPLE_ENCODER_QSV));
		}
		if (service_supports_encoder(vcodecs, "obs_qsv11_av1")) {
			outputUi->simpleOutStrEncoder->addItem(ENCODER_STR("Hardware.QSV.AV1"),
							       QString(SIMPLE_ENCODER_QSV_AV1));
		}
	}
	if (service_supports_encoder(vcodecs, "ffmpeg_nvenc")) {
		outputUi->simpleOutStrEncoder->addItem(ENCODER_STR("Hardware.NVENC.H264"),
						       QString(SIMPLE_ENCODER_NVENC));
	}
	if (service_supports_encoder(vcodecs, "obs_nvenc_av1_tex")) {
		outputUi->simpleOutStrEncoder->addItem(ENCODER_STR("Hardware.NVENC.AV1"),
						       QString(SIMPLE_ENCODER_NVENC_AV1));
	}
#ifdef ENABLE_HEVC
	if (service_supports_encoder(vcodecs, "h265_texture_amf")) {
		outputUi->simpleOutStrEncoder->addItem(ENCODER_STR("Hardware.AMD.HEVC"),
						       QString(SIMPLE_ENCODER_AMD_HEVC));
	}
	if (service_supports_encoder(vcodecs, "ffmpeg_hevc_nvenc")) {
		outputUi->simpleOutStrEncoder->addItem(ENCODER_STR("Hardware.NVENC.HEVC"),
						       QString(SIMPLE_ENCODER_NVENC_HEVC));
	}
#endif
	if (service_supports_encoder(vcodecs, "h264_texture_amf")) {
		outputUi->simpleOutStrEncoder->addItem(ENCODER_STR("Hardware.AMD.H264"), QString(SIMPLE_ENCODER_AMD));
	}
	if (service_supports_encoder(vcodecs, "av1_texture_amf")) {
		outputUi->simpleOutStrEncoder->addItem(ENCODER_STR("Hardware.AMD.AV1"),
						       QString(SIMPLE_ENCODER_AMD_AV1));
	}
	if (service_supports_encoder(vcodecs, "ffmpeg_vaapi_tex")) {
		outputUi->simpleOutStrEncoder->addItem(ENCODER_STR("Hardware.VAAPI.H264"), QString("vaapi"));
	}
	if (PlatformSupportsSimpleAppleEncoders()) {
		if (service_supports_encoder(vcodecs, "com.apple.videotoolbox.videoencoder.ave.avc")) {
			outputUi->simpleOutStrEncoder->addItem(ENCODER_STR("Hardware.Apple.H264"),
							       QString(SIMPLE_ENCODER_APPLE_H264));
		}
#ifdef ENABLE_HEVC
		if (service_supports_encoder(vcodecs, "com.apple.videotoolbox.videoencoder.ave.hevc")) {
			outputUi->simpleOutStrEncoder->addItem(ENCODER_STR("Hardware.Apple.HEVC"),
							       QString(SIMPLE_ENCODER_APPLE_HEVC));
		}
#endif
	}
	if (service_supports_encoder(acodecs, "CoreAudio_AAC") || service_supports_encoder(acodecs, "libfdk_aac") ||
	    service_supports_encoder(acodecs, "ffmpeg_aac")) {
		outputUi->simpleOutStrAEncoder->addItem(QTStr("Basic.Settings.Output.Simple.Codec.AAC.Default"), "aac");
	}
	if (service_supports_encoder(acodecs, "ffmpeg_opus")) {
		outputUi->simpleOutStrAEncoder->addItem(QTStr("Basic.Settings.Output.Simple.Codec.Opus"), "opus");
	}
#undef ENCODER_STR

	/* ------------------------------------------------- */
	/* Find fallback encoders                            */

	if (!lastAdvVideoEnc.isEmpty()) {
		int encoder_idx = outputUi->advOutEncoder->findData(lastAdvVideoEnc);
		if (encoder_idx == -1) {
			lastAdvVideoEnc = get_adv_fallback(lastAdvVideoEnc);
			outputUi->advOutEncoder->setProperty("changed", QVariant(true));
			OutputsChanged();
		}

		encoder_idx = outputUi->advOutEncoder->findData(lastAdvVideoEnc);
		s2.unblock();
		outputUi->advOutEncoder->setCurrentIndex(encoder_idx);
	}

	if (!lastAdvAudioEnc.isEmpty()) {
		int encoder_idx = outputUi->advOutAEncoder->findData(lastAdvAudioEnc);
		if (encoder_idx == -1) {
			lastAdvAudioEnc = get_adv_audio_fallback(lastAdvAudioEnc);
			outputUi->advOutAEncoder->setProperty("changed", QVariant(true));
			OutputsChanged();
		}

		encoder_idx = outputUi->advOutAEncoder->findData(lastAdvAudioEnc);
		s4.unblock();
		outputUi->advOutAEncoder->setCurrentIndex(encoder_idx);
	}

	if (!lastVideoEnc.isEmpty()) {
		int encoder_idx = outputUi->simpleOutStrEncoder->findData(lastVideoEnc);
		if (encoder_idx == -1) {
			lastVideoEnc = get_simple_fallback(lastVideoEnc);
			outputUi->simpleOutStrEncoder->setProperty("changed", QVariant(true));
			OutputsChanged();
		}

		encoder_idx = outputUi->simpleOutStrEncoder->findData(lastVideoEnc);
		s1.unblock();
		outputUi->simpleOutStrEncoder->setCurrentIndex(encoder_idx);
	}

	if (!lastAudioEnc.isEmpty()) {
		int encoder_idx = outputUi->simpleOutStrAEncoder->findData(lastAudioEnc);
		if (encoder_idx == -1) {
			lastAudioEnc = (lastAudioEnc == "opus") ? "aac" : "opus";
			outputUi->simpleOutStrAEncoder->setProperty("changed", QVariant(true));
			OutputsChanged();
		}

		encoder_idx = outputUi->simpleOutStrAEncoder->findData(lastAudioEnc);
		s3.unblock();
		outputUi->simpleOutStrAEncoder->setCurrentIndex(encoder_idx);
	}
}

struct LadderOwnedSetting {
	std::string bitrate;
	std::string preset;
	std::string tune;
	std::string bframes;
	std::string lookahead;
};

static mtv_ladder_value ladder_setting_from_json(const nlohmann::json &settings, const char *key, std::string &storage)
{
	mtv_ladder_value value = {};

	if (!settings.is_object()) {
		return value;
	}

	auto it = settings.find(key);
	if (it == settings.end() || it->is_null()) {
		return value;
	}
	if (it->is_string()) {
		value.kind = MTV_LADDER_STRING;
		storage = it->get<std::string>();
		value.text = storage.c_str();
		return value;
	}
	if (it->is_number_unsigned()) {
		const auto wide = it->get<unsigned long long>();
		if (wide > (unsigned long long)LLONG_MAX) {
			value.kind = MTV_LADDER_RAW;
			storage = it->dump();
			value.text = storage.c_str();
			return value;
		}
		value.kind = MTV_LADDER_INT;
		value.integer = (long long)wide;
		return value;
	}
	if (it->is_number_integer()) {
		value.kind = MTV_LADDER_INT;
		value.integer = it->get<long long>();
		return value;
	}
	if (it->is_boolean()) {
		value.kind = MTV_LADDER_BOOL;
		value.boolean = it->get<bool>() ? 1 : 0;
		return value;
	}

	value.kind = MTV_LADDER_RAW;
	storage = it->dump();
	value.text = storage.c_str();
	return value;
}

static void ladder_set_cell(QTableWidget *table, int row, int column, const QString &text)
{
	auto *item = new QTableWidgetItem(text);
	item->setFlags(Qt::ItemIsEnabled);
	table->setItem(row, column, item);
}

static void setup_ladder_table(QTableWidget *table)
{
	table->setColumnCount(10);
	table->setHorizontalHeaderLabels({QTStr("Basic.Settings.Stream.MultitrackVideoLadder.Col.Track"),
					  QTStr("Basic.Settings.Stream.MultitrackVideoLadder.Col.Canvas"),
					  QTStr("Basic.Settings.Stream.MultitrackVideoLadder.Col.Encoder"),
					  QTStr("Basic.Settings.Stream.MultitrackVideoLadder.Col.Resolution"),
					  QTStr("Basic.Settings.Stream.MultitrackVideoLadder.Col.Fps"),
					  QTStr("Basic.Settings.Stream.MultitrackVideoLadder.Col.Bitrate"),
					  QTStr("Basic.Settings.Stream.MultitrackVideoLadder.Col.Preset"),
					  QTStr("Basic.Settings.Stream.MultitrackVideoLadder.Col.Tune"),
					  QTStr("Basic.Settings.Stream.MultitrackVideoLadder.Col.BFrames"),
					  QTStr("Basic.Settings.Stream.MultitrackVideoLadder.Col.Lookahead")});
	table->setEditTriggers(QAbstractItemView::NoEditTriggers);
	table->setSelectionMode(QAbstractItemView::NoSelection);
	table->setFocusPolicy(Qt::NoFocus);
	table->verticalHeader()->setVisible(false);
	table->horizontalHeader()->setStretchLastSection(true);
	table->setWordWrap(false);
	table->setTextElideMode(Qt::ElideRight);
}

static void show_ladder(Ui::OBSBasicSettingsStream *streamUi, const GoLiveApi::Config &config,
			const QStringList &canvasNames)
{
	auto *table = streamUi->multitrackVideoLadder;
	const size_t rung_count = config.encoder_configurations.size();
	const size_t audio_count = config.audio_configurations.live.size();
	std::vector<LadderOwnedSetting> owned(rung_count);
	std::vector<mtv_ladder_rung> rungs(rung_count);
	std::vector<std::string> canvas_storage;
	std::vector<const char *> canvas_names;
	std::vector<std::string> audio_codecs(audio_count);
	std::vector<std::string> audio_bitrates(audio_count);
	std::vector<mtv_ladder_audio> audio_in(audio_count);
	std::vector<mtv_ladder_row> rows(rung_count);
	std::vector<mtv_ladder_audio_out> audio_out(audio_count);
	const std::string fps_label = QTStr("Basic.Settings.Stream.MultitrackVideoLadder.CanvasFps").toStdString();

	setup_ladder_table(table);
	canvas_storage.reserve(static_cast<size_t>(canvasNames.size()));
	for (const QString &name : canvasNames) {
		canvas_storage.push_back(name.toStdString());
	}
	canvas_names.reserve(canvas_storage.size());
	for (const std::string &name : canvas_storage) {
		canvas_names.push_back(name.c_str());
	}

	for (size_t i = 0; i < rung_count; i++) {
		const auto &encoder = config.encoder_configurations[i];
		mtv_ladder_rung &rung = rungs[i];

		rung.encoder = encoder.type.c_str();
		rung.width = encoder.width;
		rung.height = encoder.height;
		rung.has_fps = encoder.framerate.has_value() ? 1 : 0;
		if (encoder.framerate) {
			rung.fps_num = encoder.framerate->numerator;
			rung.fps_den = encoder.framerate->denominator;
		}
		rung.canvas_index = encoder.canvas_index;
		rung.bitrate = ladder_setting_from_json(encoder.settings, "bitrate", owned[i].bitrate);
		rung.preset = ladder_setting_from_json(encoder.settings, "preset", owned[i].preset);
		rung.tune = ladder_setting_from_json(encoder.settings, "tune", owned[i].tune);
		rung.bframes = ladder_setting_from_json(encoder.settings, "bf", owned[i].bframes);
		rung.lookahead = ladder_setting_from_json(encoder.settings, "lookahead", owned[i].lookahead);
	}

	for (size_t i = 0; i < audio_count; i++) {
		const auto &audio = config.audio_configurations.live[i];

		audio_codecs[i] = audio.codec;
		audio_in[i].codec = audio_codecs[i].c_str();
		audio_in[i].channels = audio.channels;
		audio_in[i].bitrate = ladder_setting_from_json(audio.settings, "bitrate", audio_bitrates[i]);
	}

	mtv_ladder_in in = {};
	in.rungs = rungs.empty() ? nullptr : rungs.data();
	in.rung_count = rung_count;
	in.canvas_names = canvas_names.empty() ? nullptr : canvas_names.data();
	in.canvas_count = canvas_names.size();
	in.canvas_fps_label = fps_label.c_str();
	in.audio = audio_in.empty() ? nullptr : audio_in.data();
	in.audio_count = audio_count;
	in.config_id = config.meta.config_id.c_str();

	mtv_ladder_out out = {};
	out.rows = rows.empty() ? nullptr : rows.data();
	out.audio = audio_out.empty() ? nullptr : audio_out.data();
	mtv_ladder_fill(&in, &out);

	table->setRowCount((int)out.row_count);
	for (size_t i = 0; i < out.row_count; i++) {
		const mtv_ladder_row &row = rows[i];
		int table_row = (int)i;

		ladder_set_cell(table, table_row, 0, QString::fromUtf8(row.track));
		ladder_set_cell(table, table_row, 1, QString::fromUtf8(row.canvas));
		ladder_set_cell(table, table_row, 2, QString::fromUtf8(row.encoder));
		ladder_set_cell(table, table_row, 3, QString::fromUtf8(row.resolution));
		ladder_set_cell(table, table_row, 4, QString::fromUtf8(row.fps));
		ladder_set_cell(table, table_row, 5, QString::fromUtf8(row.bitrate));
		ladder_set_cell(table, table_row, 6, QString::fromUtf8(row.preset));
		ladder_set_cell(table, table_row, 7, QString::fromUtf8(row.tune));
		ladder_set_cell(table, table_row, 8, QString::fromUtf8(row.bframes));
		ladder_set_cell(table, table_row, 9, QString::fromUtf8(row.lookahead));
	}
	table->resizeColumnsToContents();

	QString config_id = QString::fromUtf8(out.config_id).toHtmlEscaped();
	QString fetched = QDateTime::currentDateTime().toString(Qt::ISODate).toHtmlEscaped();
	QString summary;
	if (out.any_bitrate) {
		summary = QTStr("Basic.Settings.Stream.MultitrackVideoLadder.Summary")
				  .arg(config_id, fetched, QString::number(out.total_bitrate_kbps));
	} else {
		summary = QTStr("Basic.Settings.Stream.MultitrackVideoLadder.SummaryNoBitrate").arg(config_id, fetched);
	}

	QStringList audio_parts;
	for (size_t i = 0; i < out.audio_count; i++) {
		audio_parts << QTStr("Basic.Settings.Stream.MultitrackVideoLadder.AudioTrack")
				       .arg(QString::fromUtf8(audio_out[i].codec).toHtmlEscaped())
				       .arg(audio_out[i].channels)
				       .arg(QString::fromUtf8(audio_out[i].bitrate).toHtmlEscaped());
	}
	if (!audio_parts.isEmpty()) {
		summary += QStringLiteral("<br/>");
		summary += QTStr("Basic.Settings.Stream.MultitrackVideoLadder.Audio").arg(audio_parts.join(", "));
	}

	streamUi->multitrackVideoLadderStatus->setTextFormat(Qt::RichText);
	streamUi->multitrackVideoLadderStatus->setText(summary);
}

void OBSBasicSettings::UpdateMultitrackVideoLadderStale()
{
	if (!streamUi) {
		return;
	}

	streamUi->multitrackVideoLadderStale->setVisible(streamUi->multitrackVideoLadder->rowCount() > 0 &&
							 multitrackLadderKey != MultitrackVideoLadderRequestKey());
}

QString OBSBasicSettings::MultitrackVideoLadderRequestKey() const
{
	const QString vod = QString::number(VodTrackEnabled());

	return streamUi->service->currentText() + '\n' + streamUi->key->text() + '\n' + streamUi->customServer->text() +
	       '\n' + QString::number(streamUi->multitrackVideoMaximumAggregateBitrateAuto->isChecked()) + '\n' +
	       QString::number(streamUi->multitrackVideoMaximumAggregateBitrate->value()) + '\n' +
	       QString::number(streamUi->multitrackVideoMaximumVideoTracksAuto->isChecked()) + '\n' +
	       QString::number(streamUi->multitrackVideoMaximumVideoTracks->value()) + '\n' +
	       streamUi->multitrackVideoAdditionalCanvas->currentData().toString() + '\n' + vod + '\n' +
	       QString::number(IsCustomService()) + '\n' +
	       QString::number(streamUi->multitrackVideoConfigOverrideEnable->isChecked()) + '\n' +
	       streamUi->multitrackVideoConfigOverride->toPlainText();
}

void OBSBasicSettings::PreviewMultitrackVideoLadder()
{
	auto fail = [&](const QString &message, bool rich) {
		streamUi->multitrackVideoLadder->setRowCount(0);
		multitrackLadderKey.clear();
		streamUi->multitrackVideoLadderStale->setVisible(false);
		streamUi->multitrackVideoLadderStatus->setTextFormat(rich ? Qt::RichText : Qt::PlainText);
		streamUi->multitrackVideoLadderStatus->setText(message);
	};

	std::vector<OBSCanvasAutoRelease> canvases;
	QStringList canvasNames;
	canvases.emplace_back(obs_get_main_canvas());
	canvasNames << QTStr("Basic.Settings.Stream.MultitrackVideoLadder.CanvasMain");

	const QString extra = streamUi->multitrackVideoAdditionalCanvas->currentData().toString();
	if (!extra.isEmpty()) {
		obs_canvas_t *canvas = obs_get_canvas_by_uuid(extra.toUtf8().constData());
		if (!canvas) {
			fail(QTStr("FailedToStartStream.MissingCanvas"), false);
			return;
		}
		canvasNames << QString::fromUtf8(obs_canvas_get_name(canvas));
		canvases.emplace_back(canvas);
	}

	if (IsCustomService()) {
		if (!streamUi->multitrackVideoConfigOverrideEnable->isChecked()) {
			fail(QTStr("Basic.Settings.Stream.MultitrackVideoLadder.CustomNeedsOverride"), false);
			return;
		}

		try {
			auto parsed = nlohmann::json::parse(
				streamUi->multitrackVideoConfigOverride->toPlainText().toStdString());
			GoLiveApi::Config config = parsed;
			show_ladder(streamUi.get(), config, canvasNames);
			multitrackLadderKey = MultitrackVideoLadderRequestKey();
			streamUi->multitrackVideoLadderStale->setVisible(false);
		} catch (const nlohmann::json::exception &exception) {
			fail(QTStr("FailedToStartStream.InvalidCustomConfig") + QStringLiteral("\n") +
				     QString::fromUtf8(exception.what()),
			     false);
		}
		return;
	}

	if (streamUi->key->text().trimmed().isEmpty()) {
		fail(QTStr("Basic.Settings.Stream.MultitrackVideoLadder.NeedKey"), false);
		return;
	}

	OBSDataAutoRelease service_settings = obs_data_create();
	obs_data_set_string(service_settings, "service", QT_TO_UTF8(streamUi->service->currentText()));
	OBSServiceAutoRelease service = obs_service_create_private("rtmp_common", "ladder preview", service_settings);
	if (!service) {
		fail(QTStr("FailedToStartStream.MissingConfigURL"), false);
		return;
	}

	const QString url = MultitrackVideoAutoConfigURL(service);
	if (url.isEmpty()) {
		fail(QTStr("FailedToStartStream.MissingConfigURL"), false);
		return;
	}

	std::optional<uint64_t> maximum_aggregate_bitrate;
	if (!streamUi->multitrackVideoMaximumAggregateBitrateAuto->isChecked()) {
		maximum_aggregate_bitrate = (uint64_t)streamUi->multitrackVideoMaximumAggregateBitrate->value();
	}
	std::optional<uint32_t> maximum_video_tracks;
	if (!streamUi->multitrackVideoMaximumVideoTracksAuto->isChecked()) {
		maximum_video_tracks = (uint32_t)streamUi->multitrackVideoMaximumVideoTracks->value();
	}

	const bool vod_track = VodTrackEnabled();

	auto multitrack_video_name = QTStr("Basic.Settings.Stream.MultitrackVideoLabel");
	OBSDataAutoRelease created_settings = obs_service_get_settings(service);
	if (obs_data_has_user_value(created_settings, "multitrack_video_name")) {
		multitrack_video_name = obs_data_get_string(created_settings, "multitrack_video_name");
	}

	streamUi->multitrackVideoLadderStatus->setTextFormat(Qt::PlainText);
	streamUi->multitrackVideoLadderStatus->setText(QTStr("Basic.Settings.Stream.MultitrackVideoLadder.Fetching"));
	struct WaitCursor {
		WaitCursor() { QApplication::setOverrideCursor(Qt::WaitCursor); }
		~WaitCursor() { QApplication::restoreOverrideCursor(); }
	} wait_cursor;
	QApplication::processEvents(QEventLoop::ExcludeUserInputEvents);

	try {
		auto post_data = constructGoLivePost(streamUi->key->text(), maximum_aggregate_bitrate,
						     maximum_video_tracks, vod_track, canvases);
		auto config = DownloadGoLiveConfig(this, url, post_data, multitrack_video_name, false);
		show_ladder(streamUi.get(), config, canvasNames);
		multitrackLadderKey = MultitrackVideoLadderRequestKey();
		streamUi->multitrackVideoLadderStale->setVisible(false);
	} catch (const MultitrackVideoError &error) {
		QString message = error.error.isEmpty() ? QTStr("Basic.Settings.Stream.MultitrackVideoLadder.Help")
							: error.error;
		fail(message, message.contains('<'));
	}
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef SRT_PROTOCOL
#undef RIST_PROTOCOL
#undef DISCONNECT_COMFIRM_TITLE
#undef DISCONNECT_COMFIRM_TEXT
#undef TEXT_USE_STREAM_ENC
