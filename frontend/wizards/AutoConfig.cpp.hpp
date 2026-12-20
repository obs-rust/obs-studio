#include "frontend/build/frontend-wizards.pch.hpp"

constexpr std::string_view AutoConfigServiceFileName = "service.json";

static OBSData OpenServiceSettings(std::string &type)
{
	const OBSBasic *basic = OBSBasic::Get();
	const OBSProfile &currentProfile = basic->GetCurrentProfile();

	const std::filesystem::path jsonFilePath =
		currentProfile.path / std::filesystem::u8path(AutoConfigServiceFileName);

	if (!std::filesystem::exists(jsonFilePath)) {
		return OBSData();
	}

	OBSDataAutoRelease data = obs_data_create_from_json_file_safe(jsonFilePath.u8string().c_str(), "bak");

	obs_data_set_default_string(data, "type", "rtmp_common");
	type = obs_data_get_string(data, "type");

	OBSDataAutoRelease settings = obs_data_get_obj(data, "settings");

	return settings.Get();
}

static void GetServiceInfo(std::string &type, std::string &service, std::string &server, std::string &key)
{
	OBSData settings = OpenServiceSettings(type);

	service = obs_data_get_string(settings, "service");
	server = obs_data_get_string(settings, "server");
	key = obs_data_get_string(settings, "key");
}

AutoConfig::AutoConfig(QWidget *parent) : QWizard(parent)
{
	EnableThreadedMessageBoxes(true);

	calldata_t cd = {0};
	calldata_set_int(&cd, "seconds", 5);

	proc_handler_t *ph = obs_get_proc_handler();
	proc_handler_call(ph, "twitch_ingests_refresh", &cd);
	proc_handler_call(ph, "amazon_ivs_ingests_refresh", &cd);
	calldata_free(&cd);

	OBSBasic *main = OBSBasic::Get();
	main->EnableOutputs(false);

	installEventFilter(CreateShortcutFilter(this));

	std::string serviceType;
	GetServiceInfo(serviceType, serviceName, server, key);
	if (PlatformUseModernWizardStyle()) {
		setWizardStyle(QWizard::ModernStyle);
	}
	streamPage = new AutoConfigStreamPage();

	setPage(Page::StartPage, new AutoConfigStartPage());
	setPage(Page::VideoPage, new AutoConfigVideoPage());
	setPage(Page::StreamPage, streamPage);
	setPage(Page::TestPage, new AutoConfigTestPage());
	setWindowTitle(QTStr("Basic.AutoConfig"));
	setWindowFlags(windowFlags() & ~Qt::WindowContextHelpButtonHint);

	obs_video_info ovi;
	obs_get_video_info(&ovi);

	baseResolutionCX = static_cast<int>(ovi.base_width);
	baseResolutionCY = static_cast<int>(ovi.base_height);

	/* ----------------------------------------- */
	/* check to see if Twitch's "auto" available */

	OBSDataAutoRelease twitchSettings = obs_data_create();

	obs_data_set_string(twitchSettings, "service", "Twitch");

	OBSProperties props = obs_get_service_properties("rtmp_common");
	obs_properties_apply_settings(props, twitchSettings);

	obs_property_t *p = obs_properties_get(props, "server");
	const char *first = obs_property_list_item_string(p, 0);
	twitchAuto = strcmp(first, "auto") == 0;

	/* ----------------------------------------- */
	/* check to see if Amazon IVS "auto" entries are available */

	OBSDataAutoRelease amazonIVSSettings = obs_data_create();

	obs_data_set_string(amazonIVSSettings, "service", "Amazon IVS");

	props = obs_get_service_properties("rtmp_common");
	obs_properties_apply_settings(props, amazonIVSSettings);

	p = obs_properties_get(props, "server");
	first = obs_property_list_item_string(p, 0);
	amazonIVSAuto = strncmp(first, "auto", 4) == 0;

	/* ----------------------------------------- */
	/* load service/servers                      */

	customServer = serviceType == "rtmp_custom";

	QComboBox *serviceList = streamPage->ui->service;

	if (!serviceName.empty()) {
		serviceList->blockSignals(true);

		int count = serviceList->count();
		bool found = false;

		for (int i = 0; i < count; i++) {
			QString name = serviceList->itemText(i);

			if (name == serviceName.c_str()) {
				serviceList->setCurrentIndex(i);
				found = true;
				break;
			}
		}

		if (!found) {
			serviceList->insertItem(0, serviceName.c_str());
			serviceList->setCurrentIndex(0);
		}

		serviceList->blockSignals(false);
	}

	streamPage->UpdateServerList();
	streamPage->UpdateKeyLink();
	streamPage->UpdateMoreInfoLink();
	streamPage->lastService.clear();

	if (!customServer) {
		QComboBox *serverList = streamPage->ui->server;
		int idx = serverList->findData(QString(server.c_str()));
		if (idx == -1) {
			idx = 0;
		}

		serverList->setCurrentIndex(idx);
	} else {
		streamPage->ui->customServer->setText(server.c_str());
		int idx = streamPage->ui->service->findData(QVariant((int)ListOpt::Custom));
		streamPage->ui->service->setCurrentIndex(idx);
	}

	if (!key.empty()) {
		streamPage->ui->key->setText(key.c_str());
	}

	TestHardwareEncoding();

	int bitrate = static_cast<int>(config_get_int(main->Config(), "SimpleOutput", "VBitrate"));
	bool multitrackVideoEnabled = config_has_user_value(main->Config(), "Stream1", "EnableMultitrackVideo")
					      ? config_get_bool(main->Config(), "Stream1", "EnableMultitrackVideo")
					      : true;
	streamPage->ui->bitrate->setValue(bitrate);
	streamPage->ui->useMultitrackVideo->setChecked(hardwareEncodingAvailable && multitrackVideoEnabled);
	streamPage->ServiceChanged();

	if (!hardwareEncodingAvailable) {
		delete streamPage->ui->preferHardware;
		streamPage->ui->preferHardware = nullptr;
	} else {
		/* Newer generations of NVENC have a high enough quality to
		 * bitrate ratio that if NVENC is available, it makes sense to
		 * just always prefer hardware encoding by default */
		bool preferHardwareEncoding = hardware.nvenc || hardware.apple || os_get_physical_cores() <= 4;
		streamPage->ui->preferHardware->setChecked(preferHardwareEncoding);
	}

	setOptions(QWizard::WizardOptions());
	setButtonText(QWizard::FinishButton, QTStr("Basic.AutoConfig.ApplySettings"));
	setButtonText(QWizard::BackButton, QTStr("Back"));
	setButtonText(QWizard::NextButton, QTStr("Next"));
	setButtonText(QWizard::CancelButton, QTStr("Cancel"));
}

AutoConfig::~AutoConfig()
{
	OBSBasic *main = OBSBasic::Get();
	main->EnableOutputs(true);
	EnableThreadedMessageBoxes(false);
}

extern bool EncoderAvailable(const char *encoder);

void AutoConfig::TestHardwareEncoding()
{
	const char *appleId = "com.apple.videotoolbox.videoencoder.ave.avc";
	hardware.nvenc = EncoderAvailable("ffmpeg_nvenc") || EncoderAvailable("obs_nvenc_h264_tex");
	hardware.qsv = EncoderAvailable("obs_qsv11_v2");
	hardware.amd = EncoderAvailable("h264_texture_amf");
	hardware.apple = PlatformSupportsAppleHardwareEncoder(appleId) && EncoderAvailable(appleId);
	hardware.vaapi = EncoderAvailable("ffmpeg_vaapi_tex");
	hardwareEncodingAvailable = AutoConfigPolicy::streamEncoder(hardware, true, false) != Encoder::x264;
}

bool AutoConfig::CanTestServer(const char *serverAddress)
{
	if (!testRegions || (regionUS && regionEU && regionAsia && regionOther)) {
		return true;
	}

	if (service == Service::Twitch) {
		if (astrcmp_n(serverAddress, "US West:", 8) == 0 || astrcmp_n(serverAddress, "US East:", 8) == 0 ||
		    astrcmp_n(serverAddress, "US Central:", 11) == 0) {
			return regionUS;
		} else if (astrcmp_n(serverAddress, "EU:", 3) == 0) {
			return regionEU;
		} else if (astrcmp_n(serverAddress, "Asia:", 5) == 0) {
			return regionAsia;
		} else if (regionOther) {
			return true;
		}
	} else {
		return true;
	}

	return false;
}

void AutoConfig::done(int result)
{
	QWizard::done(result);

	if (result == QDialog::Accepted) {
		auto *testPage = static_cast<AutoConfigTestPage *>(page(Page::TestPage));
		const auto plan = SavePlan(testPage->ui->switchOutputMode->isChecked());
		if (plan.stream) {
			SaveStreamSettings();
		}
		SaveLatencySettings(plan);
		SaveSettings(plan);

#ifdef YOUTUBE_ENABLED
		if (YouTubeAppDock::IsYTServiceSelected()) {
			OBSBasic *main = OBSBasic::Get();
			main->NewYouTubeAppDock();
		}
#endif
	}
}

inline const char *AutoConfig::GetEncoderId(Encoder enc)
{
	switch (enc) {
	case Encoder::NVENC:
		return SIMPLE_ENCODER_NVENC;
	case Encoder::QSV:
		return SIMPLE_ENCODER_QSV;
	case Encoder::AMD:
		return SIMPLE_ENCODER_AMD;
	case Encoder::Apple:
		return SIMPLE_ENCODER_APPLE_H264;
	case Encoder::VAAPI:
		return "vaapi";
	default:
		return SIMPLE_ENCODER_X264;
	}
};

AutoConfigPolicy::OutputMode AutoConfig::CurrentOutputMode() const
{
	using AutoConfigPolicy::OutputMode;
	const char *mode = config_get_string(OBSBasic::Get()->Config(), "Output", "Mode");
	if (mode && astrcmpi(mode, "Advanced") == 0) {
		return OutputMode::Advanced;
	}
	if (mode && astrcmpi(mode, "Simple") == 0) {
		return OutputMode::Simple;
	}
	return OutputMode::Unset;
}

AutoConfigPolicy::SavePlan AutoConfig::SavePlan(bool switchToSimple) const
{
	return AutoConfigPolicy::savePlan(usage, CurrentOutputMode(), switchToSimple, recording,
					  fpsType != FPSType::UseCurrent);
}

QString AutoConfig::CurrentFps() const
{
	uint32_t num, den;
	OBSBasic::Get()->GetConfigFPS(num, den);
	return den > 1 ? QString::number(static_cast<double>(num) / den, 'f', 2) : QString::number(num);
}

const char *AutoConfig::RecordingQualityId() const
{
	return recording.quality == AutoConfigPolicy::Quality::High ? "Small" : "Stream";
}

bool AutoConfig::SaveStreamKey() const
{
#ifdef YOUTUBE_ENABLED
	return !streamPage->auth || !IsYouTubeService(serviceName);
#else
	return true;
#endif
}

bool AutoConfig::AutomaticAggregateBitrate() const
{
	return multitrackVideo.bitrate && multitrackVideo.targetBitrate &&
	       static_cast<double>(*multitrackVideo.bitrate) / *multitrackVideo.targetBitrate >= 0.90;
}

void AutoConfig::SaveStreamSettings()
{
	OBSBasic *main = OBSBasic::Get();

	/* ---------------------------------- */
	/* save service                       */

	const char *service_id = customServer ? "rtmp_custom" : "rtmp_common";

	obs_service_t *oldService = main->GetService();
	OBSDataAutoRelease hotkeyData = obs_hotkeys_save_service(oldService);

	OBSDataAutoRelease settings = obs_data_create();

	if (!customServer) {
		obs_data_set_string(settings, "service", serviceName.c_str());
	}
	obs_data_set_string(settings, "server", server.c_str());
	if (SaveStreamKey()) {
		obs_data_set_string(settings, "key", key.c_str());
	}

	OBSServiceAutoRelease newService = obs_service_create(service_id, "default_service", settings, hotkeyData);

	if (!newService) {
		return;
	}

	main->SetService(newService);
	main->SaveService();
	main->auth = streamPage->auth;
	if (!!main->auth) {
		main->auth->LoadUI();
		main->SetBroadcastFlowEnabled(main->auth->broadcastFlow());
	} else {
		main->SetBroadcastFlowEnabled(false);
	}

	/* ---------------------------------- */
	/* save stream settings               */

	config_set_int(main->Config(), "SimpleOutput", "VBitrate", idealBitrate);
	config_set_string(main->Config(), "SimpleOutput", "StreamEncoder", GetEncoderId(streamingEncoder));
	config_remove_value(main->Config(), "SimpleOutput", "UseAdvanced");

	config_set_bool(main->Config(), "Stream1", "EnableMultitrackVideo", multitrackVideo.testSuccessful);

	if (multitrackVideo.targetBitrate.has_value()) {
		config_set_int(main->Config(), "Stream1", "MultitrackVideoTargetBitrate",
			       *multitrackVideo.targetBitrate);
	} else {
		config_remove_value(main->Config(), "Stream1", "MultitrackVideoTargetBitrate");
	}

	if (AutomaticAggregateBitrate()) {
		config_set_bool(main->Config(), "Stream1", "MultitrackVideoMaximumAggregateBitrateAuto", true);
	} else if (multitrackVideo.bitrate.has_value()) {
		config_set_bool(main->Config(), "Stream1", "MultitrackVideoMaximumAggregateBitrateAuto", false);
		config_set_int(main->Config(), "Stream1", "MultitrackVideoMaximumAggregateBitrate",
			       *multitrackVideo.bitrate);
	}
}

void AutoConfig::SaveLatencySettings(AutoConfigPolicy::SavePlan plan)
{
	using namespace AutoConfigPolicy;
	auto *user = App()->GetUserConfig();
	auto *profile = OBSBasic::Get()->Config();

	applyLatency(plan, lowLatency,
		     [user, profile](LatencyScope scope, const char *section, const char *key, const char *,
				     bool value) {
			     auto *config = scope == LatencyScope::User ? user : profile;
			     config_set_bool(config, section, key, value);
			     if (scope == LatencyScope::User) {
				     (void)config_save_safe(user, "tmp", nullptr);
			     }
		     });
}

void AutoConfig::SaveSettings(AutoConfigPolicy::SavePlan plan)
{
	OBSBasic *main = OBSBasic::Get();

	if (plan.recordingEncoder) {
		config_set_string(main->Config(), "SimpleOutput", "RecEncoder", GetEncoderId(recording.encoder));
	}

	AutoConfigPolicy::applyOutputMode(plan, [main](const char *mode) {
		config_set_string(main->Config(), "Output", "Mode", mode);
	});
	if (plan.recordingQuality) {
		config_set_string(main->Config(), "SimpleOutput", "RecQuality", RecordingQualityId());
	}
	config_set_int(main->Config(), "Video", "BaseCX", baseResolutionCX);
	config_set_int(main->Config(), "Video", "BaseCY", baseResolutionCY);
	config_set_int(main->Config(), "Video", "OutputCX", idealResolutionCX);
	config_set_int(main->Config(), "Video", "OutputCY", idealResolutionCY);

	if (plan.fps) {
		config_set_uint(main->Config(), "Video", "FPSType", 0);
		config_set_string(main->Config(), "Video", "FPSCommon", std::to_string(idealFPSNum).c_str());
	}

	main->ResetVideo();
	main->ResetOutputs();
	config_save_safe(main->Config(), "tmp", nullptr);
}
