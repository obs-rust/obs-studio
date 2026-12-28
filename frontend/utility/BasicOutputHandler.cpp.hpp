#include "frontend/build/frontend-utility-basicoutputhandler.pch.hpp"

using namespace std;

extern bool EncoderAvailable(const char *encoder);

volatile bool streaming_active = false;
volatile bool recording_active = false;
volatile bool recording_paused = false;
volatile bool replaybuf_active = false;
volatile bool virtualcam_active = false;

void OBSStreamStarting(void *data, calldata_t *params)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	obs_output_t *obj = (obs_output_t *)calldata_ptr(params, "output");

	int sec = (int)obs_output_get_active_delay(obj);
	if (sec == 0) {
		return;
	}

	output->delayActive = true;
	QMetaObject::invokeMethod(output->main, &OBSBasic::StreamDelayStarting, sec);
}

void OBSStreamStopping(void *data, calldata_t *params)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	obs_output_t *obj = (obs_output_t *)calldata_ptr(params, "output");

	int sec = (int)obs_output_get_active_delay(obj);
	if (sec == 0) {
		QMetaObject::invokeMethod(output->main, &OBSBasic::StreamStopping);
	} else {
		QMetaObject::invokeMethod(output->main, &OBSBasic::StreamDelayStopping, sec);
	}
}

void OBSStartStreaming(void *data, calldata_t * /* params */)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	output->streamingActive = true;
	os_atomic_set_bool(&streaming_active, true);
	QMetaObject::invokeMethod(output->main, &OBSBasic::StreamingStart);
}

void OBSStopStreaming(void *data, calldata_t *params)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	int code = (int)calldata_int(params, "code");
	const char *last_error = calldata_string(params, "last_error");

	QString arg_last_error = QString::fromUtf8(last_error);

	output->streamingActive = false;
	output->delayActive = false;
	output->multitrackVideoActive = false;
	os_atomic_set_bool(&streaming_active, false);
	QMetaObject::invokeMethod(output->main, &OBSBasic::StreamingStop, code, arg_last_error);
}

void OBSStartRecording(void *data, calldata_t * /* params */)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);

	output->recordingActive = true;
	os_atomic_set_bool(&recording_active, true);
	QMetaObject::invokeMethod(output->main, &OBSBasic::RecordingStart);
}

void OBSStopRecording(void *data, calldata_t *params)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	int code = (int)calldata_int(params, "code");
	const char *last_error = calldata_string(params, "last_error");

	QString arg_last_error = QString::fromUtf8(last_error);

	output->recordingActive = false;
	os_atomic_set_bool(&recording_active, false);
	os_atomic_set_bool(&recording_paused, false);
	QMetaObject::invokeMethod(output->main, &OBSBasic::RecordingStop, code, arg_last_error);
}

void OBSRecordStopping(void *data, calldata_t * /* params */)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	QMetaObject::invokeMethod(output->main, &OBSBasic::RecordStopping);
}

void OBSRecordFileChanged(void *data, calldata_t *params)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	const char *next_file = calldata_string(params, "next_file");

	QString arg_last_file = QString::fromUtf8(output->lastRecordingPath.c_str());

	QMetaObject::invokeMethod(output->main, &OBSBasic::RecordingFileChanged, arg_last_file);

	output->lastRecordingPath = next_file;
}

void OBSStartReplayBuffer(void *data, calldata_t * /* params */)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);

	output->replayBufferActive = true;
	os_atomic_set_bool(&replaybuf_active, true);
	QMetaObject::invokeMethod(output->main, &OBSBasic::ReplayBufferStart);
}

void OBSStopReplayBuffer(void *data, calldata_t *params)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	int code = (int)calldata_int(params, "code");

	output->replayBufferActive = false;
	os_atomic_set_bool(&replaybuf_active, false);
	QMetaObject::invokeMethod(output->main, &OBSBasic::ReplayBufferStop, code);
}

void OBSReplayBufferStopping(void *data, calldata_t * /* params */)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	QMetaObject::invokeMethod(output->main, &OBSBasic::ReplayBufferStopping);
}

void OBSReplayBufferSaved(void *data, calldata_t * /* params */)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	QMetaObject::invokeMethod(output->main, &OBSBasic::ReplayBufferSaved, Qt::QueuedConnection);
}

void OBSReplayBufferSaveFailed(void *data, calldata_t * /* params */)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	QMetaObject::invokeMethod(output->main, &OBSBasic::ReplayBufferSaveFailed, Qt::QueuedConnection);
}

static void OBSStartVirtualCam(void *data, calldata_t * /* params */)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);

	output->virtualCamActive = true;
	os_atomic_set_bool(&virtualcam_active, true);
	QMetaObject::invokeMethod(output->main, &OBSBasic::OnVirtualCamStart);
}

static void OBSStopVirtualCam(void *data, calldata_t *params)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	int code = (int)calldata_int(params, "code");

	output->virtualCamActive = false;
	os_atomic_set_bool(&virtualcam_active, false);
	QMetaObject::invokeMethod(output->main, &OBSBasic::OnVirtualCamStop, code);
}

static void OBSDeactivateVirtualCam(void *data, calldata_t * /* params */)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	output->DestroyVirtualCamView();
}

bool return_first_id(void *data, const char *id)
{
	const char **output = (const char **)data;

	*output = id;
	return false;
}

const char *GetStreamOutputType(const obs_service_t *service)
{
	const char *protocol = obs_service_get_protocol(service);
	const char *output = nullptr;

	if (!protocol) {
		blog(LOG_WARNING, "The service '%s' has no protocol set", obs_service_get_id(service));
		return nullptr;
	}

	if (!obs_is_output_protocol_registered(protocol)) {
		blog(LOG_WARNING, "The protocol '%s' is not registered", protocol);
		return nullptr;
	}

	/* Check if the service has a preferred output type */
	output = obs_service_get_preferred_output_type(service);
	if (output) {
		if ((obs_get_output_flags(output) & OBS_OUTPUT_SERVICE) != 0) {
			return output;
		}

		blog(LOG_WARNING, "The output '%s' is not registered, fallback to another one", output);
	}

	/* Otherwise, prefer first-party output types */
	if (can_use_output(protocol, "rtmp_output", "RTMP", "RTMPS")) {
		return "rtmp_output";
	} else if (can_use_output(protocol, "ffmpeg_hls_muxer", "HLS")) {
		return "ffmpeg_hls_muxer";
	} else if (can_use_output(protocol, "ffmpeg_mpegts_muxer", "SRT", "RIST")) {
		return "ffmpeg_mpegts_muxer";
	}

	/* If third-party protocol, use the first enumerated type */
	obs_enum_output_types_with_protocol(protocol, &output, return_first_id);
	if (output) {
		return output;
	}

	blog(LOG_WARNING, "No output compatible with the service '%s' is registered", obs_service_get_id(service));

	return nullptr;
}

BasicOutputHandler::BasicOutputHandler(OBSBasic *main_) : main(main_)
{
	if (main->vcamEnabled) {
		virtualCam = obs_output_create(VIRTUAL_CAM_ID, "virtualcam_output", nullptr, nullptr);

		signal_handler_t *signal = obs_output_get_signal_handler(virtualCam);
		startVirtualCam.Connect(signal, "start", OBSStartVirtualCam, this);
		stopVirtualCam.Connect(signal, "stop", OBSStopVirtualCam, this);
		deactivateVirtualCam.Connect(signal, "deactivate", OBSDeactivateVirtualCam, this);
	}

	auto service = main_->GetService();
	OBSDataAutoRelease settings = obs_service_get_settings(service);
	auto multitrack_enabled = config_get_bool(main->Config(), "Stream1", "EnableMultitrackVideo") &&
				  (obs_data_has_user_value(settings, "multitrack_video_configuration_url") ||
				   strcmp(obs_service_get_id(service), "rtmp_custom") == 0);

	if (multitrack_enabled) {
		multitrackVideo = make_unique<MultitrackVideoOutput>();
	}

	if (config_get_int(main->Config(), "Stream1", "WHIPSimulcastTotalLayers") > 1) {
		whipSimulcastEncoders = make_unique<WHIPSimulcastEncoders>();
	}
}

extern void log_vcam_changed(const VCamConfig &config, bool starting);

bool BasicOutputHandler::StartVirtualCam()
{
	if (!main->vcamEnabled) {
		return false;
	}

	bool typeIsProgram = main->vcamConfig.type == VCamOutputType::ProgramView;

	if (!virtualCamView && !typeIsProgram) {
		virtualCamView = obs_view_create();
	}

	UpdateVirtualCamOutputSource();

	if (!virtualCamVideo) {
		virtualCamVideo = typeIsProgram ? obs_get_video() : obs_view_add(virtualCamView);

		if (!virtualCamVideo) {
			return false;
		}
	}

	obs_output_set_media(virtualCam, virtualCamVideo, obs_get_audio());

	VCamAudioOutputSettings audio = VCamAudioToOutput(main->vcamConfig.audio);
	OBSDataAutoRelease vcamSettings = obs_data_create();
	obs_data_set_bool(vcamSettings, "audio_enabled", audio.audio_enabled);
	obs_data_set_int(vcamSettings, "audio_track", audio.audio_track);
	obs_data_set_string(vcamSettings, "audio_device", audio.audio_device.c_str());
	obs_data_set_string(vcamSettings, "audio_backend", audio.audio_backend.c_str());
	obs_output_update(virtualCam, vcamSettings);
	if (!Active()) {
		SetupOutputs();
	}

	bool success = obs_output_start(virtualCam);
	if (!success) {
		QString errorReason;

		const char *error = obs_output_get_last_error(virtualCam);
		if (error) {
			errorReason = QT_UTF8(error);
		} else {
			errorReason = QTStr("Output.StartFailedGeneric");
		}

		QMessageBox::critical(main, QTStr("Output.StartVirtualCamFailed"), errorReason);

		DestroyVirtualCamView();
	}

	log_vcam_changed(main->vcamConfig, true);

	return success;
}

void BasicOutputHandler::StopVirtualCam()
{
	if (main->vcamEnabled) {
		obs_output_stop(virtualCam);
	}
}

bool BasicOutputHandler::VirtualCamActive() const
{
	if (main->vcamEnabled) {
		return obs_output_active(virtualCam);
	}
	return false;
}

void BasicOutputHandler::UpdateVirtualCamOutputSource()
{
	if (!main->vcamEnabled || !virtualCamView) {
		return;
	}

	OBSSourceAutoRelease source;

	switch (main->vcamConfig.type) {
	case VCamOutputType::Invalid:
	case VCamOutputType::ProgramView:
		DestroyVirtualCameraScene();
		return;
	case VCamOutputType::PreviewOutput: {
		DestroyVirtualCameraScene();
		OBSSource s = main->GetCurrentSceneSource();
		obs_source_get_ref(s);
		source = s.Get();
		break;
	}
	case VCamOutputType::SceneOutput:
		DestroyVirtualCameraScene();
		source = obs_get_source_by_name(main->vcamConfig.scene.c_str());
		break;
	case VCamOutputType::SourceOutput:
		OBSSourceAutoRelease s = obs_get_source_by_name(main->vcamConfig.source.c_str());

		if (!vCamSourceScene) {
			vCamSourceScene = obs_scene_create_private("vcam_source");
		}
		source = obs_source_get_ref(obs_scene_get_source(vCamSourceScene));

		if (vCamSourceSceneItem && (obs_sceneitem_get_source(vCamSourceSceneItem) != s)) {
			obs_sceneitem_remove(vCamSourceSceneItem);
			vCamSourceSceneItem = nullptr;
		}

		if (!vCamSourceSceneItem) {
			vCamSourceSceneItem = obs_scene_add(vCamSourceScene, s);

			obs_sceneitem_set_bounds_type(vCamSourceSceneItem, OBS_BOUNDS_SCALE_INNER);
			obs_sceneitem_set_bounds_alignment(vCamSourceSceneItem, OBS_ALIGN_CENTER);

			const struct vec2 size = {
				(float)obs_source_get_width(source),
				(float)obs_source_get_height(source),
			};
			obs_sceneitem_set_bounds(vCamSourceSceneItem, &size);
		}
		break;
	}

	OBSSourceAutoRelease current = obs_view_get_source(virtualCamView, 0);
	if (source != current) {
		obs_view_set_source(virtualCamView, 0, source);
	}
}

void BasicOutputHandler::DestroyVirtualCamView()
{
	if (main->vcamConfig.type == VCamOutputType::ProgramView) {
		virtualCamVideo = nullptr;
		return;
	}

	if (virtualCam && obs_output_video(virtualCam) == virtualCamVideo) {
		obs_output_set_media(virtualCam, nullptr, obs_get_audio());
	}

	obs_view_remove(virtualCamView);
	obs_view_set_source(virtualCamView, 0, nullptr);
	virtualCamVideo = nullptr;

	obs_view_destroy(virtualCamView);
	virtualCamView = nullptr;

	DestroyVirtualCameraScene();
}

void BasicOutputHandler::DestroyVirtualCameraScene()
{
	if (!vCamSourceScene) {
		return;
	}

	obs_scene_release(vCamSourceScene);
	vCamSourceScene = nullptr;
	vCamSourceSceneItem = nullptr;
}

const char *FindAudioEncoderFromCodec(const char *type)
{
	const char *alt_enc_id = nullptr;
	size_t i = 0;

	while (obs_enum_encoder_types(i++, &alt_enc_id)) {
		const char *codec = obs_get_encoder_codec(alt_enc_id);
		if (strcmp(type, codec) == 0) {
			return alt_enc_id;
		}
	}

	return nullptr;
}

void clear_archive_encoder(obs_output_t *output, const char *expected_name)
{
	obs_encoder_t *last = obs_output_get_audio_encoder(output, 1);
	bool clear = false;

	/* ensures that we don't remove twitch's soundtrack encoder */
	if (last) {
		const char *name = obs_encoder_get_name(last);
		clear = name && strcmp(name, expected_name) == 0;
		obs_encoder_release(last);
	}

	if (clear) {
		obs_output_set_audio_encoder(output, nullptr, 1);
	}
}

void BasicOutputHandler::SetupAutoRemux(const char *&container)
{
	bool autoRemux = config_get_bool(main->Config(), "Video", "AutoRemux");
	if (autoRemux && strcmp(container, "mp4") == 0) {
		container = "mkv";
	}
}

const char *RecordingContainer(const obs_output_t *output, const char *configured)
{
	const char *id = output ? obs_output_get_id(output) : nullptr;

	/* The muxer the output was built with cannot change while it runs: a
	 * RecFormat2 changed since (SetProfileParameter, #6078) applies at the
	 * next start. */
	if (id) {
		if (strcmp(id, "mp4_output") == 0) {
			return "mp4";
		} else if (strcmp(id, "mov_output") == 0) {
			return "mov";
		}
	}

	return configured;
}

std::string BasicOutputHandler::GetRecordingFilename(const char *path, const char *container, bool noSpace,
						     bool overwrite, const char *format, bool ffmpeg,
						     std::string *reservedPath)
{
	if (!ffmpeg) {
		SetupAutoRemux(container);
	}

	bool reserved = false;
	string dst = GetOutputFilename(path, container, noSpace, overwrite, format, &reserved);
	lastRecordingPath = dst;
	if (reservedPath) {
		*reservedPath = reserved ? dst : string();
	}
	return dst;
}

void BasicOutputHandler::ReleaseRecordingReservation()
{
	if (!reservedRecordingPath.empty()) {
		output_filename_release(reservedRecordingPath.c_str());
		reservedRecordingPath.clear();
	}
}

extern std::string DeserializeConfigText(const char *text);

std::shared_future<void> BasicOutputHandler::SetupMultitrackVideo(obs_service_t *service, std::string audio_encoder_id,
								  size_t main_audio_mixer,
								  std::optional<size_t> vod_track_mixer,
								  std::function<void(std::optional<bool>)> continuation)
{
	auto start_streaming_guard = std::make_shared<StartMultitrackVideoStreamingGuard>();
	if (!multitrackVideo) {
		continuation(std::nullopt);
		return start_streaming_guard->GetFuture();
	}

	multitrackVideoActive = false;

	streamDelayStarting.Disconnect();
	streamStopping.Disconnect();
	startStreaming.Disconnect();
	stopStreaming.Disconnect();

	bool is_custom = strncmp("rtmp_custom", obs_service_get_type(service), 11) == 0;

	std::optional<std::string> custom_config = std::nullopt;
	if (config_get_bool(main->Config(), "Stream1", "MultitrackVideoConfigOverrideEnabled")) {
		custom_config = DeserializeConfigText(
			config_get_string(main->Config(), "Stream1", "MultitrackVideoConfigOverride"));
	}

	std::optional<QString> extraCanvasUUID;
	const char *uuid = config_get_string(main->Config(), "Stream1", "MultitrackExtraCanvas");
	if (uuid && *uuid) {
		extraCanvasUUID = uuid;
	}

	OBSDataAutoRelease settings = obs_service_get_settings(service);
	QString key = obs_data_get_string(settings, "key");

	const char *service_name = "<unknown>";
	if (is_custom && obs_data_has_user_value(settings, "service_name")) {
		service_name = obs_data_get_string(settings, "service_name");
	} else if (!is_custom) {
		service_name = obs_data_get_string(settings, "service");
	}

	std::optional<std::string> custom_rtmp_url;
	std::optional<bool> use_rtmps;
	auto server = obs_data_get_string(settings, "server");
	if (strncmp(server, "auto", 4) != 0) {
		custom_rtmp_url = server;
	} else {
		QString server_ = server;
		use_rtmps = server_.contains("rtmps", Qt::CaseInsensitive);
	}

	auto service_custom_server = obs_data_get_bool(settings, "using_custom_server");
	if (custom_rtmp_url.has_value()) {
		blog(LOG_INFO, "Using %sserver '%s'", service_custom_server ? "custom " : "", custom_rtmp_url->c_str());
	}

	auto maximum_aggregate_bitrate =
		config_get_bool(main->Config(), "Stream1", "MultitrackVideoMaximumAggregateBitrateAuto")
			? std::nullopt
			: std::make_optional<uint32_t>(
				  config_get_int(main->Config(), "Stream1", "MultitrackVideoMaximumAggregateBitrate"));

	auto maximum_video_tracks = config_get_bool(main->Config(), "Stream1", "MultitrackVideoMaximumVideoTracksAuto")
					    ? std::nullopt
					    : std::make_optional<uint32_t>(config_get_int(
						      main->Config(), "Stream1", "MultitrackVideoMaximumVideoTracks"));

	auto stream_dump_config = GenerateMultitrackVideoStreamDumpConfig();
	bool disable_b_frames = config_get_bool(main->Config(), "Stream1", "MultitrackVideoDisableBFrames");
	bool disable_lookahead = config_get_bool(main->Config(), "Stream1", "MultitrackVideoDisableLookahead");
	const char *preset_value = config_get_string(main->Config(), "Stream1", "MultitrackVideoPreset");
	const char *tune_value = config_get_string(main->Config(), "Stream1", "MultitrackVideoTune");
	std::string preset_override = preset_value ? preset_value : "";
	std::string tune_override = tune_value ? tune_value : "";

	auto continue_on_main_thread = [&, start_streaming_guard, service = OBSService{service},
					continuation =
						std::move(continuation)](std::optional<MultitrackVideoError> error) {
		if (error) {
			OBSDataAutoRelease service_settings = obs_service_get_settings(service);
			auto multitrack_video_name = QTStr("Basic.Settings.Stream.MultitrackVideoLabel");
			if (obs_data_has_user_value(service_settings, "multitrack_video_name")) {
				multitrack_video_name = obs_data_get_string(service_settings, "multitrack_video_name");
			}

			multitrackVideoActive = false;
			SettleStreamDumpReservation(false);
			if (!error->ShowDialog(main, multitrack_video_name)) {
				return continuation(false);
			}
			return continuation(std::nullopt);
		}

		multitrackVideoActive = true;

		auto signal_handler = multitrackVideo->StreamingSignalHandler();

		streamDelayStarting.Connect(signal_handler, "starting", OBSStreamStarting, this);
		streamStopping.Connect(signal_handler, "stopping", OBSStreamStopping, this);

		startStreaming.Connect(signal_handler, "start", OBSStartStreaming, this);
		stopStreaming.Connect(signal_handler, "stop", OBSStopStreaming, this);
		return continuation(true);
	};

	QThreadPool::globalInstance()->start([=, main = main, multitrackVideo = multitrackVideo.get(),
					      service_name = std::string{service_name}, service = OBSService{service},
					      stream_dump_config = OBSData{stream_dump_config},
					      start_streaming_guard = start_streaming_guard]() mutable {
		std::optional<MultitrackVideoError> error;
		try {
			multitrackVideo->PrepareStreaming(main, service_name.c_str(), service, custom_rtmp_url, key,
							  audio_encoder_id.c_str(), maximum_aggregate_bitrate,
							  maximum_video_tracks, custom_config, stream_dump_config,
							  main_audio_mixer, vod_track_mixer, use_rtmps, extraCanvasUUID,
							  disable_b_frames, disable_lookahead, preset_override.c_str(),
							  tune_override.c_str());
		} catch (const MultitrackVideoError &error_) {
			error.emplace(error_);
		}

		QMetaObject::invokeMethod(main, [=] { continue_on_main_thread(error); });
	});

	return start_streaming_guard->GetFuture();
}

OBSDataAutoRelease BasicOutputHandler::GenerateMultitrackVideoStreamDumpConfig()
{
	auto stream_dump_enabled = config_get_bool(main->Config(), "Stream1", "MultitrackVideoStreamDumpEnabled");

	if (!stream_dump_enabled) {
		return nullptr;
	}

	const char *path = config_get_string(main->Config(), "SimpleOutput", "FilePath");
	bool noSpace = config_get_bool(main->Config(), "SimpleOutput", "FileNameWithoutSpace");
	const char *filenameFormat = config_get_string(main->Config(), "Output", "FilenameFormatting");
	bool overwriteIfExists = config_get_bool(main->Config(), "Output", "OverwriteIfExists");
	bool useMP4 = config_get_bool(main->Config(), "Stream1", "MultitrackVideoStreamDumpAsMP4");

	string f;

	OBSDataAutoRelease settings = obs_data_create();
	f = GetFormatString(filenameFormat, nullptr, nullptr);
	string reservedPath;
	string strPath = GetRecordingFilename(path, useMP4 ? "mp4" : "flv", noSpace, overwriteIfExists, f.c_str(),
					      // never remux stream dump
					      false, &reservedPath);
	output_filename_reservation_hold(&streamDumpReservation, reservedPath.c_str());
	obs_data_set_string(settings, "path", strPath.c_str());

	if (useMP4) {
		obs_data_set_bool(settings, "use_mp4", true);
		obs_data_set_string(settings, "muxer_settings", "write_encoder_info=1");
	}

	return settings;
}

void BasicOutputHandler::SettleStreamDumpReservation(bool dumpStarted)
{
	if (dumpStarted) {
		output_filename_reservation_hand_over(&streamDumpReservation);
	} else {
		output_filename_reservation_cancel(&streamDumpReservation);
	}
}

static void OBSStopCompanionRecording(void *data, calldata_t *params)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	int code = static_cast<int>(calldata_int(params, "code"));
	const char *last_error = calldata_string(params, "last_error");
	obs_output_t *stoppingOutput = static_cast<obs_output_t *>(calldata_ptr(params, "output"));

	if (output->main) {
		const QString errStr = QString::fromUtf8(last_error ? last_error : "");
		OBSWeakOutput weakStopping = stoppingOutput ? OBSGetWeakRef(stoppingOutput) : OBSWeakOutput{};
		QMetaObject::invokeMethod(
			output->main,
			[m = output->main, weakStopping, code, errStr]() {
				OBSOutput strongStopping = OBSGetStrongRef(weakStopping);
				if (!strongStopping) {
					return;
				}
				m->OnCompanionRecordingStopped(strongStopping, code, errStr);
			},
			Qt::QueuedConnection);
	}
}

static void OBSStartCompanionStreaming(void *data, calldata_t *params)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	obs_output_t *startingOutput = static_cast<obs_output_t *>(calldata_ptr(params, "output"));

	if (output->main && startingOutput) {
		OBSWeakOutput weakStarting = OBSGetWeakRef(startingOutput);
		QMetaObject::invokeMethod(
			output->main,
			[m = output->main, weakStarting]() {
				OBSOutput strongStarting = OBSGetStrongRef(weakStarting);
				if (!strongStarting) {
					return;
				}
				m->OnCompanionStreamingConnected(strongStarting);
			},
			Qt::QueuedConnection);
	}
}

static void OBSStopCompanionStreaming(void *data, calldata_t *params)
{
	BasicOutputHandler *output = static_cast<BasicOutputHandler *>(data);
	int code = static_cast<int>(calldata_int(params, "code"));
	const char *last_error = calldata_string(params, "last_error");
	obs_output_t *stoppingOutput = static_cast<obs_output_t *>(calldata_ptr(params, "output"));

	if (output->main) {
		const QString errStr = QString::fromUtf8(last_error ? last_error : "");
		OBSWeakOutput weakStopping = stoppingOutput ? OBSGetWeakRef(stoppingOutput) : OBSWeakOutput{};
		QMetaObject::invokeMethod(
			output->main,
			[m = output->main, weakStopping, code, errStr]() {
				OBSOutput strongStopping = OBSGetStrongRef(weakStopping);
				if (!strongStopping) {
					return;
				}
				m->OnCompanionStreamingStopped(strongStopping, code, errStr);
			},
			Qt::QueuedConnection);
	}
}

static obs_encoder_t *CreateCompanionVideoEncoder(const PortraitCanvasConfig &cfg, obs_output_t *fileOutput,
						  obs_output_t *streamOutput, video_t *companionVideo)
{
	obs_encoder_t *refEnc = nullptr;
	if (fileOutput && obs_output_active(fileOutput)) {
		refEnc = obs_output_get_video_encoder(fileOutput);
	}
	if (!refEnc && streamOutput && obs_output_active(streamOutput)) {
		refEnc = obs_output_get_video_encoder(streamOutput);
	}
	const char *inheritedId = refEnc ? obs_encoder_get_id(refEnc) : nullptr;
	const std::string resolvedId = ResolveCompanionEncoderId(cfg.recEncoderId, inheritedId);
	const bool inheritedSameEncoder = cfg.recEncoderId.empty() && refEnc != nullptr;
	OBSDataAutoRelease videoSettings = obs_data_create();
	if (inheritedSameEncoder) {
		OBSDataAutoRelease refSettings = obs_encoder_get_settings(refEnc);
		if (refSettings) {
			obs_data_apply(videoSettings, refSettings);
		}
	}
	if (cfg.recBitrateKbps > 0) {
		obs_data_set_int(videoSettings, "bitrate",
				 static_cast<long long>(ClampCompanionBitrateKbps(cfg.recBitrateKbps, 8000)));
	}

	obs_encoder_t *enc =
		obs_video_encoder_create(resolvedId.c_str(), "companion_canvas_video_rec", videoSettings, nullptr);
	if (!enc && resolvedId != "obs_x264") {
		blog(LOG_WARNING, "Companion recording: encoder '%s' unavailable, falling back to obs_x264",
		     resolvedId.c_str());
		OBSDataAutoRelease fallbackSettings = obs_data_create();
		if (cfg.recBitrateKbps > 0) {
			obs_data_set_int(fallbackSettings, "bitrate",
					 static_cast<long long>(ClampCompanionBitrateKbps(cfg.recBitrateKbps, 8000)));
		}
		enc = obs_video_encoder_create("obs_x264", "companion_canvas_video_rec", fallbackSettings, nullptr);
	}
	if (!enc) {
		blog(LOG_WARNING, "Companion recording failed: could not create video encoder");
		return nullptr;
	}
	obs_encoder_set_video(enc, companionVideo);
	return enc;
}

static obs_encoder_t *CreateCompanionStreamVideoEncoder(const PortraitCanvasConfig &cfg, obs_output_t *streamOutput,
							video_t *companionVideo)
{
	obs_encoder_t *refEnc = (streamOutput && obs_output_active(streamOutput))
					? obs_output_get_video_encoder(streamOutput)
					: nullptr;
	const char *inheritedId = refEnc ? obs_encoder_get_id(refEnc) : nullptr;
	const std::string resolvedId = ResolveCompanionEncoderId(cfg.streamEncoderId, inheritedId);
	const bool inheritedSameEncoder = cfg.streamEncoderId.empty() && refEnc != nullptr;
	OBSDataAutoRelease videoSettings = obs_data_create();
	if (inheritedSameEncoder) {
		OBSDataAutoRelease refSettings = obs_encoder_get_settings(refEnc);
		if (refSettings) {
			obs_data_apply(videoSettings, refSettings);
		}
	}
	const uint32_t bitrateKbps = ClampCompanionBitrateKbps(cfg.streamBitrateKbps, 6000);
	obs_data_set_int(videoSettings, "bitrate", static_cast<long long>(bitrateKbps));
	if (!obs_data_has_user_value(videoSettings, "rate_control")) {
		obs_data_set_string(videoSettings, "rate_control", "CBR");
	}
	if (!obs_data_has_user_value(videoSettings, "keyint_sec")) {
		obs_data_set_int(videoSettings, "keyint_sec", 2);
	}

	obs_encoder_t *enc =
		obs_video_encoder_create(resolvedId.c_str(), "companion_canvas_video_stream", videoSettings, nullptr);
	if (!enc && resolvedId != "obs_x264") {
		blog(LOG_WARNING, "Companion streaming: encoder '%s' unavailable, falling back to obs_x264",
		     resolvedId.c_str());
		OBSDataAutoRelease fallbackSettings = obs_data_create();
		obs_data_set_int(fallbackSettings, "bitrate", static_cast<long long>(bitrateKbps));
		obs_data_set_string(fallbackSettings, "rate_control", "CBR");
		obs_data_set_int(fallbackSettings, "keyint_sec", 2);
		enc = obs_video_encoder_create("obs_x264", "companion_canvas_video_stream", fallbackSettings, nullptr);
	}
	if (!enc) {
		blog(LOG_WARNING, "Companion streaming failed: could not create video encoder");
		return nullptr;
	}
	obs_encoder_set_video(enc, companionVideo);
	return enc;
}

static obs_data_t *BuildCompanionOutputSettings(obs_output_t *fileOutput, const std::string &targetPath)
{
	obs_data_t *outSettings = obs_data_create();
	obs_data_set_string(outSettings, "path", targetPath.c_str());
	if (!fileOutput || !obs_output_active(fileOutput)) {
		return outSettings;
	}
	OBSDataAutoRelease mainSettings = obs_output_get_settings(fileOutput);
	const char *muxerSettings = mainSettings ? obs_data_get_string(mainSettings, "muxer_settings") : nullptr;
	if (muxerSettings && *muxerSettings) {
		obs_data_set_string(outSettings, "muxer_settings", muxerSettings);
	}
	return outSettings;
}

static void AttachCompanionAudioEncoders(obs_output_t *fileOutput, obs_output_t *companionOutput,
					 OBSEncoderAutoRelease &fallbackAudio)
{
	size_t attachedAudio = 0;
	if (fileOutput && obs_output_active(fileOutput)) {
		for (size_t i = 0; i < MAX_AUDIO_MIXES; i++) {
			obs_encoder_t *aenc = obs_output_get_audio_encoder(fileOutput, i);
			if (aenc) {
				obs_output_set_audio_encoder(companionOutput, aenc, attachedAudio++);
			}
		}
	}
	if (attachedAudio > 0) {
		return;
	}
	fallbackAudio = obs_audio_encoder_create("ffmpeg_aac", "companion_canvas_audio_rec", nullptr, 0, nullptr);
	if (fallbackAudio) {
		obs_encoder_set_audio(fallbackAudio, obs_get_audio());
		obs_output_set_audio_encoder(companionOutput, fallbackAudio, 0);
	}
}

static bool CompanionUsesAdvancedOutput(config_t *config)
{
	const char *mode = config_get_string(config, "Output", "Mode");
	return mode && astrcmpi(mode, "Advanced") == 0;
}

static bool CompanionUsesFFmpegRecording(config_t *config)
{
	const char *type = config_get_string(config, "AdvOut", "RecType");
	return type && astrcmpi(type, "FFmpeg") == 0;
}

static std::string ResolveCompanionOutputId(OBSBasic *main, const PortraitCanvasConfig &cfg, obs_output_t *fileOutput)
{
	if (!cfg.recFormat.empty()) {
		return ResolveCompanionOutputIdForFormat(cfg.recFormat);
	}
	if (fileOutput && obs_output_active(fileOutput)) {
		const char *mainOutId = obs_output_get_id(fileOutput);
		if (mainOutId && strcmp(mainOutId, "ffmpeg_output") != 0) {
			return std::string(mainOutId);
		}
	}
	config_t *config = main ? main->Config() : nullptr;
	if (!config) {
		return "ffmpeg_muxer";
	}
	const bool adv = CompanionUsesAdvancedOutput(config);
	if (adv && CompanionUsesFFmpegRecording(config)) {
		return "ffmpeg_muxer";
	}
	const char *fmt = config_get_string(config, adv ? "AdvOut" : "SimpleOutput", "RecFormat2");
	if (fmt && *fmt) {
		return ResolveCompanionOutputIdForFormat(fmt);
	}
	return "ffmpeg_muxer";
}

static video_t *ResolveCompanionVideo(OBSBasic *main)
{
	if (!main) {
		return nullptr;
	}
	PortraitCanvasConfig cfg = main->GetEffectivePortraitCanvasConfig();
	if (!cfg.enabled) {
		return nullptr;
	}
	OBSCanvas canvas = main->GetPortraitCanvas();
	return canvas ? obs_canvas_get_video(canvas) : nullptr;
}

struct CompanionRecordingKeys {
	const char *section;
	const char *path;
	const char *format;
	const char *noSpace;
	bool ffmpeg;
};

static CompanionRecordingKeys CompanionPathKeys(config_t *config)
{
	if (!CompanionUsesAdvancedOutput(config)) {
		return {"SimpleOutput", "FilePath", "RecFormat2", "FileNameWithoutSpace", false};
	}
	if (CompanionUsesFFmpegRecording(config)) {
		return {"AdvOut", "FFFilePath", "FFExtension", "FFFileNameWithoutSpace", true};
	}
	return {"AdvOut", "RecFilePath", "RecFormat2", "RecFileNameWithoutSpace", false};
}

static std::string ResolveStandaloneCompanionRecordingPath(OBSBasic *main, const PortraitCanvasConfig &cfg,
							   CanvasOrientation orient, std::string &reservedPath)
{
	config_t *config = main ? main->Config() : nullptr;
	if (!config) {
		return {};
	}

	const auto keys = CompanionPathKeys(config);
	const char *dir = cfg.recPath.empty() ? config_get_string(config, keys.section, keys.path)
					      : cfg.recPath.c_str();
	const char *container = cfg.recFormat.empty() ? config_get_string(config, keys.section, keys.format)
						      : cfg.recFormat.c_str();
	const bool noSpace = config_get_bool(config, keys.section, keys.noSpace);
	const bool ffmpegRec = cfg.recFormat.empty() && keys.ffmpeg;

	if (!dir || !*dir) {
		return {};
	}
	if (!container || !*container) {
		container = "mkv";
	}
	if (!ffmpegRec && config_get_bool(config, "Video", "AutoRemux") && strcmp(container, "mp4") == 0) {
		container = "mkv";
	}

	const char *filenameFormat = config_get_string(main->Config(), "Output", "FilenameFormatting");
	const bool overwrite = config_get_bool(main->Config(), "Output", "OverwriteIfExists");
	std::string fmt = GetFormatString(filenameFormat, nullptr, nullptr);
	fmt += (orient == CanvasOrientation::Landscape) ? "_landscape" : "_portrait";

	bool reserved = false;
	std::string dst = GetOutputFilename(dir, container, noSpace, overwrite, fmt.c_str(), &reserved);
	reservedPath = reserved ? dst : std::string();
	return dst;
}

bool BasicOutputHandler::StartCompanionRecording(const std::string &mainPath, CompanionRecordTrigger trigger)
{
	if (!main) {
		return false;
	}

	const PortraitCanvasConfig cfg = main->GetEffectivePortraitCanvasConfig();
	bool shouldStart = false;
	switch (trigger) {
	case CompanionRecordTrigger::Manual:
		shouldStart = companionRecordState.OnManualStart(cfg);
		break;
	case CompanionRecordTrigger::LinkedMainStream:
		shouldStart = companionRecordState.OnMainStreamStart(cfg);
		break;
	case CompanionRecordTrigger::LinkedMainRecord:
		shouldStart = companionRecordState.OnMainRecordStart(cfg);
		break;
	case CompanionRecordTrigger::None:
		return false;
	}

	if (!shouldStart) {
		main->UpdatePortraitCanvasDockUI();
		return false;
	}

	/* Reject overlapping starts while a prior companion recording is still
	 * asynchronously flushing to disk (#7469). */
	if (CompanionRecordingActive()) {
		companionRecordState.MarkStartFailed(trigger);
		main->UpdatePortraitCanvasDockUI();
		return false;
	}

	video_t *companionVideo = ResolveCompanionVideo(main);
	if (!companionVideo) {
		companionRecordState.MarkStartFailed(trigger);
		return false;
	}

	/* Ensure main outputs/encoders are initialized before Active() becomes
	 * true, matching StartVirtualCam() (#7469). */
	if (!Active()) {
		SetupOutputs();
	}

	const CanvasOrientation orient = main->GetPortraitCompanionOrientation();
	reservedCompanionRecordingPath.clear();
	std::string targetPath;
	if (!mainPath.empty() && cfg.recPath.empty() && cfg.recFormat.empty()) {
		targetPath = CompanionRecordingPath(mainPath, orient);
	} else {
		targetPath = ResolveStandaloneCompanionRecordingPath(main, cfg, orient, reservedCompanionRecordingPath);
	}
	if (targetPath.empty()) {
		companionRecordState.MarkStartFailed(trigger);
		blog(LOG_WARNING, "Companion recording failed: output path is not configured");
		main->OnCompanionRecordingFailed(QTStr("Basic.PortraitCanvas.RecordPathInvalid"));
		return false;
	}

	return StartCompanionFileOutput(targetPath, companionVideo, orient, trigger);
}

bool BasicOutputHandler::StartCompanionFileOutput(const std::string &targetPath, video_t *companionVideo,
						  CanvasOrientation orient, CompanionRecordTrigger trigger)
{
	const PortraitCanvasConfig cfg = main->GetEffectivePortraitCanvasConfig();
	ResetCompanionRecordObjects();
	OBSOutputAutoRelease activeStream = StreamingOutput();
	companionVideoEncoder = CreateCompanionVideoEncoder(cfg, fileOutput, activeStream, companionVideo);
	if (!companionVideoEncoder) {
		if (!reservedCompanionRecordingPath.empty()) {
			output_filename_release(reservedCompanionRecordingPath.c_str());
			reservedCompanionRecordingPath.clear();
		}
		companionRecordState.MarkStartFailed(trigger);
		main->OnCompanionRecordingFailed(QTStr("Output.StartFailedGeneric"));
		return false;
	}

	const std::string companionOutId = ResolveCompanionOutputId(main, cfg, fileOutput);
	OBSDataAutoRelease outSettings = BuildCompanionOutputSettings(fileOutput, targetPath);
	companionFileOutput =
		obs_output_create(companionOutId.c_str(), "companion_canvas_file_output", outSettings, nullptr);
	if (!companionFileOutput) {
		blog(LOG_WARNING, "Companion recording failed: could not create output '%s'", companionOutId.c_str());
		if (!reservedCompanionRecordingPath.empty()) {
			output_filename_release(reservedCompanionRecordingPath.c_str());
			reservedCompanionRecordingPath.clear();
		}
		ResetCompanionRecordObjects();
		companionRecordState.MarkStartFailed(trigger);
		main->OnCompanionRecordingFailed(QTStr("Output.StartFailedGeneric"));
		return false;
	}

	obs_output_set_video_encoder(companionFileOutput, companionVideoEncoder);
	AttachCompanionAudioEncoders(fileOutput, companionFileOutput, companionAudioEncoder);

	stopCompanionRecording.Connect(obs_output_get_signal_handler(companionFileOutput), "stop",
				       OBSStopCompanionRecording, this);

	companionRecordingPath = targetPath;
	if (!obs_output_start(companionFileOutput)) {
		const char *err = obs_output_get_last_error(companionFileOutput);
		const QString reason = err && *err ? QT_UTF8(err) : QTStr("Output.StartFailedGeneric");
		blog(LOG_WARNING, "Companion recording failed to start (%s): %s", targetPath.c_str(),
		     err ? err : "unknown error");
		ResetCompanionRecordObjects();
		companionRecordingPath.clear();
		if (!reservedCompanionRecordingPath.empty()) {
			output_filename_release(reservedCompanionRecordingPath.c_str());
			reservedCompanionRecordingPath.clear();
		}
		companionRecordState.MarkStartFailed(trigger);
		main->OnCompanionRecordingFailed(reason);
		return false;
	}

	companionRecordingActive = true;
	companionRecordingPaused = false;
	companionRecordState.MarkStarted();
	blog(LOG_INFO, "Companion %s recording started -> '%s'", CompanionCanvasName(orient), targetPath.c_str());
	main->OnCompanionRecordingStarted(companionFileOutput, companionRecordState.IsLinked());
	return true;
}

void BasicOutputHandler::ResetCompanionRecordObjects()
{
	stopCompanionRecording.Disconnect();
	companionFileOutput = nullptr;
	companionAudioEncoder = nullptr;
	companionVideoEncoder = nullptr;
}

void BasicOutputHandler::ResetCompanionStreamObjects()
{
	startCompanionStreaming.Disconnect();
	stopCompanionStreaming.Disconnect();
	companionStreamOutput = nullptr;
	companionStreamAudioEncoder = nullptr;
	companionStreamVideoEncoder = nullptr;
	companionStreamService = nullptr;
}

void BasicOutputHandler::StopCompanionRecording(bool force)
{
	if (!companionFileOutput) {
		ResetCompanionRecordObjects();
		companionRecordingActive = false;
		companionRecordingPaused = false;
		companionRecordState.Reset();
		return;
	}
	if (force || !obs_output_active(companionFileOutput)) {
		obs_output_force_stop(companionFileOutput);
		if (force) {
			ResetCompanionRecordObjects();
			companionRecordingActive = false;
			companionRecordingPaused = false;
			companionRecordState.Reset();
		}
	} else {
		obs_output_stop(companionFileOutput);
	}
}

bool BasicOutputHandler::FinalizeCompanionRecordingStop(obs_output_t *stoppingOutput, int code, std::string &savedPath)
{
	if (!stoppingOutput || stoppingOutput != companionFileOutput) {
		return false;
	}

	companionRecordingActive = false;
	companionRecordingPaused = false;
	companionRecordState.Reset();
	ResetCompanionRecordObjects();

	if (code != OBS_OUTPUT_SUCCESS && !reservedCompanionRecordingPath.empty()) {
		output_filename_release(reservedCompanionRecordingPath.c_str());
	}
	reservedCompanionRecordingPath.clear();

	savedPath = companionRecordingPath;
	companionRecordingPath.clear();

	if (code != OBS_OUTPUT_SUCCESS) {
		blog(LOG_WARNING, "Companion portrait/landscape recording stopped with code %d", code);
	} else if (!savedPath.empty()) {
		blog(LOG_INFO, "Companion portrait/landscape recording saved to '%s'", savedPath.c_str());
	}
	return true;
}

void BasicOutputHandler::StopCompanionRecordingForTrigger(CompanionRecordTrigger trigger, bool force)
{
	bool shouldStop = false;
	switch (trigger) {
	case CompanionRecordTrigger::LinkedMainStream:
		shouldStop = companionRecordState.OnMainStreamStop();
		break;
	case CompanionRecordTrigger::LinkedMainRecord:
		shouldStop = companionRecordState.OnMainRecordStop();
		break;
	case CompanionRecordTrigger::Manual:
		shouldStop = companionRecordState.active;
		break;
	case CompanionRecordTrigger::None:
		return;
	}

	if (shouldStop) {
		StopCompanionRecording(force);
	} else {
		if (trigger == CompanionRecordTrigger::LinkedMainRecord && companionFileOutput &&
		    obs_output_active(companionFileOutput) &&
		    (companionRecordingPaused || obs_output_paused(companionFileOutput))) {
			if (obs_output_pause(companionFileOutput, false)) {
				companionRecordingPaused = false;
				if (main) {
					main->OnCompanionRecordingPaused(false);
				}
			}
		} else if (main) {
			main->UpdatePortraitCanvasDockUI();
		}
	}
}

void BasicOutputHandler::PauseCompanionRecording(bool pause)
{
	if (!companionFileOutput || !obs_output_active(companionFileOutput)) {
		return;
	}
	if (companionRecordState.manual || !companionRecordState.linkedByMainRecord) {
		return;
	}
	if (obs_output_pause(companionFileOutput, pause)) {
		companionRecordingPaused = pause;
		if (main) {
			main->OnCompanionRecordingPaused(pause);
		}
	}
}

bool BasicOutputHandler::CompanionRecordingActive() const
{
	return companionRecordingActive;
}

static bool FailCompanionStreamStart(BasicOutputHandler *handler, bool manual, const QString &message)
{
	handler->ResetCompanionStreamObjects();
	handler->companionStreamState.MarkStartFailed(manual);
	handler->main->OnCompanionStreamingFailed(message);
	return false;
}

static bool LaunchCompanionStreamOutput(BasicOutputHandler *handler, const PortraitCanvasConfig &cfg,
					video_t *companionVideo, bool manual)
{
	handler->ResetCompanionStreamObjects();

	OBSDataAutoRelease serviceSettings = obs_data_create();
	obs_data_set_string(serviceSettings, "server", cfg.streamServerUrl.c_str());
	obs_data_set_string(serviceSettings, "key", cfg.streamKey.c_str());
	handler->companionStreamService =
		obs_service_create("rtmp_custom", "companion_canvas_stream_service", serviceSettings, nullptr);

	OBSOutputAutoRelease activeStream = handler->StreamingOutput();
	if (handler->companionStreamService) {
		handler->companionStreamVideoEncoder =
			CreateCompanionStreamVideoEncoder(cfg, activeStream, companionVideo);
	}
	if (handler->companionStreamVideoEncoder) {
		const size_t audioMixerIdx = static_cast<size_t>(ClampCompanionAudioTrack(cfg.streamAudioTrack) - 1u);
		handler->companionStreamAudioEncoder = obs_audio_encoder_create(
			"ffmpeg_aac", "companion_canvas_audio_stream", nullptr, audioMixerIdx, nullptr);
	}
	if (handler->companionStreamAudioEncoder) {
		obs_encoder_set_audio(handler->companionStreamAudioEncoder, obs_get_audio());
		handler->companionStreamOutput =
			obs_output_create("rtmp_output", "companion_canvas_stream_output", nullptr, nullptr);
	}
	if (!handler->companionStreamOutput) {
		return FailCompanionStreamStart(handler, manual, QTStr("Output.StartFailedGeneric"));
	}

	obs_output_set_video_encoder(handler->companionStreamOutput, handler->companionStreamVideoEncoder);
	obs_output_set_audio_encoder(handler->companionStreamOutput, handler->companionStreamAudioEncoder, 0);
	obs_output_set_service(handler->companionStreamOutput, handler->companionStreamService);

	handler->startCompanionStreaming.Connect(obs_output_get_signal_handler(handler->companionStreamOutput), "start",
						 OBSStartCompanionStreaming, handler);
	handler->stopCompanionStreaming.Connect(obs_output_get_signal_handler(handler->companionStreamOutput), "stop",
						OBSStopCompanionStreaming, handler);

	if (!obs_output_start(handler->companionStreamOutput)) {
		const char *err = obs_output_get_last_error(handler->companionStreamOutput);
		blog(LOG_WARNING, "Companion streaming failed to start: %s", err ? err : "unknown error");
		const QString errMsg = (err && *err) ? QT_UTF8(err) : QTStr("Output.StartFailedGeneric");
		return FailCompanionStreamStart(handler, manual, errMsg);
	}

	handler->companionStreamingActive = true;
	handler->companionStreamState.MarkStarted();
	blog(LOG_INFO, "Companion %s streaming started",
	     CompanionCanvasName(handler->main->GetPortraitCompanionOrientation()));
	handler->main->OnCompanionStreamingStarted(handler->companionStreamOutput,
						   handler->companionStreamState.IsLinked());
	return true;
}

bool BasicOutputHandler::StartCompanionStreaming(bool manual)
{
	if (!main) {
		return false;
	}

	const PortraitCanvasConfig cfg = main->GetEffectivePortraitCanvasConfig();
	const bool shouldStart = manual ? companionStreamState.OnManualStart(cfg)
					: companionStreamState.OnMainStreamStart(cfg);
	if (!shouldStart) {
		main->UpdatePortraitCanvasDockUI();
		return false;
	}

	if (companionStreamingActive || (companionStreamOutput && obs_output_active(companionStreamOutput))) {
		companionStreamState.MarkStartFailed(manual);
		main->UpdatePortraitCanvasDockUI();
		return false;
	}

	if (!IsValidCompanionStreamUrl(cfg.streamServerUrl)) {
		companionStreamState.MarkStartFailed(manual);
		blog(LOG_WARNING, "Companion streaming failed: invalid or empty RTMP/RTMPS server URL");
		main->OnCompanionStreamingFailed(QTStr("Basic.PortraitCanvas.StreamUrlInvalid"));
		return false;
	}

	video_t *companionVideo = ResolveCompanionVideo(main);
	if (!companionVideo) {
		companionStreamState.MarkStartFailed(manual);
		return false;
	}

	if (!Active()) {
		SetupOutputs();
	}

	return LaunchCompanionStreamOutput(this, cfg, companionVideo, manual);
}

void BasicOutputHandler::StopCompanionStreaming(bool force)
{
	if (!companionStreamOutput) {
		ResetCompanionStreamObjects();
		companionStreamingActive = false;
		companionStreamState.Reset();
		return;
	}
	if (force || !obs_output_active(companionStreamOutput)) {
		obs_output_force_stop(companionStreamOutput);
		if (force) {
			ResetCompanionStreamObjects();
			companionStreamingActive = false;
			companionStreamState.Reset();
		}
	} else {
		obs_output_stop(companionStreamOutput);
	}
}

void BasicOutputHandler::StopCompanionStreamingForMainStop(bool force)
{
	if (companionStreamState.OnMainStreamStop()) {
		StopCompanionStreaming(force);
	} else if (main) {
		main->UpdatePortraitCanvasDockUI();
	}
}

bool BasicOutputHandler::FinalizeCompanionStreamingStop(obs_output_t *stoppingOutput, int code)
{
	if (!stoppingOutput || stoppingOutput != companionStreamOutput) {
		return false;
	}

	companionStreamingActive = false;
	companionStreamState.Reset();
	ResetCompanionStreamObjects();
	if (code != OBS_OUTPUT_SUCCESS) {
		blog(LOG_WARNING, "Companion portrait/landscape streaming stopped with code %d", code);
	} else {
		blog(LOG_INFO, "Companion portrait/landscape streaming stopped");
	}
	return true;
}

bool BasicOutputHandler::CompanionStreamingActive() const
{
	return companionStreamingActive;
}

BasicOutputHandler *CreateSimpleOutputHandler(OBSBasic *main)
{
	return new SimpleOutput(main);
}

BasicOutputHandler *CreateAdvancedOutputHandler(OBSBasic *main)
{
	return new AdvancedOutput(main);
}
