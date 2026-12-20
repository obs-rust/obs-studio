#include "frontend/build/frontend-wizards.pch.hpp"

#define TEST_STR(x) "Basic.AutoConfig.TestPage." x
#define SUBTITLE_TESTING TEST_STR("SubTitle.Testing")
#define SUBTITLE_COMPLETE TEST_STR("SubTitle.Complete")
#define TEST_BW TEST_STR("TestingBandwidth")
#define TEST_BW_NO_OUTPUT TEST_STR("TestingBandwidth.NoOutput")
#define TEST_BW_CONNECTING TEST_STR("TestingBandwidth.Connecting")
#define TEST_BW_CONNECT_FAIL TEST_STR("TestingBandwidth.ConnectFailed")
#define TEST_BW_SERVER TEST_STR("TestingBandwidth.Server")
#define TEST_RES_VAL TEST_STR("TestingRes.Resolution")
#define TEST_RES_FAIL TEST_STR("TestingRes.Fail")
#define TEST_SE TEST_STR("TestingStreamEncoder")
#define TEST_RE TEST_STR("TestingRecordingEncoder")
#define TEST_RESULT_SE TEST_STR("Result.StreamingEncoder")
#define TEST_RESULT_RE TEST_STR("Result.RecordingEncoder")

#define wiz static_cast<AutoConfig *>(wizard())

using namespace std;

void AutoConfigTestPage::StartBandwidthStage()
{
	ui->progressLabel->setText(QTStr(TEST_BW));
	testThread = std::thread([this]() { TestBandwidthThread(); });
}

void AutoConfigTestPage::StartStreamEncoderStage()
{
	ui->progressLabel->setText(QTStr(TEST_SE));
	testThread = std::thread([this]() { TestStreamEncoderThread(); });
}

void AutoConfigTestPage::StartRecordingEncoderStage()
{
	ui->progressLabel->setText(QTStr(TEST_RE));
	testThread = std::thread([this]() { TestRecordingEncoderThread(); });
}

void AutoConfigTestPage::GetServers(std::vector<ServerInfo> &servers)
{
	OBSDataAutoRelease settings = obs_data_create();
	obs_data_set_string(settings, "service", wiz->serviceName.c_str());

	OBSProperties ppts = obs_get_service_properties("rtmp_common");
	obs_property_t *p = obs_properties_get(ppts, "service");
	obs_property_modified(p, settings);

	p = obs_properties_get(ppts, "server");
	size_t count = obs_property_list_item_count(p);
	servers.reserve(count);

	for (size_t i = 0; i < count; i++) {
		const char *name = obs_property_list_item_name(p, i);
		const char *server = obs_property_list_item_string(p, i);

		if (wiz->CanTestServer(name)) {
			ServerInfo info(name, server);
			servers.push_back(info);
		}
	}
}

static inline void string_depad_key(string &key)
{
	while (!key.empty()) {
		char ch = key.back();
		if (ch == ' ' || ch == '\t' || ch == '\n' || ch == '\r') {
			key.pop_back();
		} else {
			break;
		}
	}
}

extern const char *FindAudioEncoderFromCodec(const char *type);

static bool autoconfig_return_first_id(void *data, const char *id)
{
	const char **output = (const char **)data;

	*output = id;
	return false;
}

void AutoConfigTestPage::TestBandwidthThread()
{
	bool connected = false;
	bool stopped = false;

	TestMode testMode;
	testMode.SetVideo(128, 128, 60, 1);

	QMetaObject::invokeMethod(this, &AutoConfigTestPage::Progress, 0);

	/*
	 * create encoders
	 * create output
	 * test for 10 seconds
	 */

	QMetaObject::invokeMethod(this, &AutoConfigTestPage::UpdateMessage, QStringLiteral(""));

	/* -----------------------------------*/
	/* create obs objects                 */

	const char *serverType = wiz->customServer ? "rtmp_custom" : "rtmp_common";

	OBSEncoderAutoRelease vencoder = obs_video_encoder_create("obs_x264", "test_x264", nullptr, nullptr);
	OBSEncoderAutoRelease aencoder = obs_audio_encoder_create("ffmpeg_aac", "test_aac", nullptr, 0, nullptr);
	OBSServiceAutoRelease service = obs_service_create(serverType, "test_service", nullptr, nullptr);

	/* -----------------------------------*/
	/* configure settings                 */

	// service: "service", "server", "key"
	// vencoder: "bitrate", "rate_control",
	//           obs_service_apply_encoder_settings
	// aencoder: "bitrate"
	// output: "bind_ip" via main config -> "Output", "BindIP"
	//         obs_output_set_service

	OBSDataAutoRelease service_settings = obs_data_create();
	OBSDataAutoRelease vencoder_settings = obs_data_create();
	OBSDataAutoRelease aencoder_settings = obs_data_create();
	OBSDataAutoRelease output_settings = obs_data_create();

	std::string key = wiz->key;
	if (wiz->service == AutoConfig::Service::Twitch || wiz->service == AutoConfig::Service::AmazonIVS) {
		string_depad_key(key);
		key += "?bandwidthtest";
	} else if (wiz->serviceName == "Restream.io" || wiz->serviceName == "Restream.io - RTMP") {
		string_depad_key(key);
		key += "?test=true";
	}

	obs_data_set_string(service_settings, "service", wiz->serviceName.c_str());
	obs_data_set_string(service_settings, "key", key.c_str());

	obs_data_set_int(vencoder_settings, "bitrate", wiz->startingBitrate);
	obs_data_set_string(vencoder_settings, "rate_control", "CBR");
	obs_data_set_string(vencoder_settings, "preset", "veryfast");
	obs_data_set_int(vencoder_settings, "keyint_sec", 2);

	obs_data_set_int(aencoder_settings, "bitrate", 32);

	OBSBasic *main = OBSBasic::Get();
	const char *bind_ip = config_get_string(main->Config(), "Output", "BindIP");
	obs_data_set_string(output_settings, "bind_ip", bind_ip);

	const char *ip_family = config_get_string(main->Config(), "Output", "IPFamily");
	obs_data_set_string(output_settings, "ip_family", ip_family);

	/* -----------------------------------*/
	/* determine which servers to test    */

	std::vector<ServerInfo> servers;
	if (wiz->customServer) {
		servers.emplace_back(wiz->server.c_str(), wiz->server.c_str());
	} else {
		GetServers(servers);
	}

	/* just use the first server if it only has one alternate server,
	 * or if using Restream or Nimo TV due to their "auto" servers */
	if (servers.size() < 3 || wiz->serviceName.substr(0, 11) == "Restream.io" || wiz->serviceName == "Nimo TV") {
		servers.resize(1);

	} else if ((wiz->service == AutoConfig::Service::Twitch && wiz->twitchAuto) ||
		   (wiz->service == AutoConfig::Service::AmazonIVS && wiz->amazonIVSAuto)) {
		/* if using Twitch and "Auto" is available, test 3 closest
		 * server */
		servers.erase(servers.begin() + 1);
		servers.resize(3);
	} else if (wiz->service == AutoConfig::Service::YouTube) {
		/* Only test first set of primary + backup servers */
		servers.resize(2);
	}

	if (!wiz->serviceConfigServers.empty()) {
		if (wiz->service == AutoConfig::Service::Twitch && wiz->twitchAuto) {
			// servers from Twitch service config replace the "auto" entry
			servers.erase(servers.begin());
		}

		for (auto it = std::rbegin(wiz->serviceConfigServers); it != std::rend(wiz->serviceConfigServers);
		     it++) {
			auto same_server =
				std::find_if(std::begin(servers), std::end(servers),
					     [&](const ServerInfo &si) { return si.address == it->address; });
			if (same_server != std::end(servers)) {
				servers.erase(same_server);
			}
			servers.emplace(std::begin(servers), it->name.c_str(), it->address.c_str());
		}

		if (wiz->service == AutoConfig::Service::Twitch && wiz->twitchAuto) {
			// see above, only test 3 servers
			// rtmps urls are currently counted as separate servers
			servers.resize(3);
		}
	}

	/* -----------------------------------*/
	/* apply service settings             */

	obs_service_update(service, service_settings);
	obs_service_apply_encoder_settings(service, vencoder_settings, aencoder_settings);

	if (wiz->multitrackVideo.testSuccessful) {
		obs_data_set_int(vencoder_settings, "bitrate", wiz->startingBitrate);
	}

	/* -----------------------------------*/
	/* create output                      */

	/* Check if the service has a preferred output type */
	const char *output_type = obs_service_get_preferred_output_type(service);
	if (!output_type || (obs_get_output_flags(output_type) & OBS_OUTPUT_SERVICE) == 0) {
		/* Otherwise, prefer first-party output types */
		const char *protocol = obs_service_get_protocol(service);

		if (can_use_output(protocol, "rtmp_output", "RTMP", "RTMPS")) {
			output_type = "rtmp_output";
		} else if (can_use_output(protocol, "ffmpeg_hls_muxer", "HLS")) {
			output_type = "ffmpeg_hls_muxer";
		} else if (can_use_output(protocol, "ffmpeg_mpegts_muxer", "SRT", "RIST")) {
			output_type = "ffmpeg_mpegts_muxer";
		}

		/* If third-party protocol, use the first enumerated type */
		if (!output_type) {
			obs_enum_output_types_with_protocol(protocol, &output_type, autoconfig_return_first_id);
		}

		/* If none, fail */
		if (!output_type) {
			QMetaObject::invokeMethod(this, &AutoConfigTestPage::Failure, QTStr(TEST_BW_NO_OUTPUT));
			return;
		}
	}

	OBSOutputAutoRelease output = obs_output_create(output_type, "test_stream", nullptr, nullptr);
	obs_output_update(output, output_settings);

	const char *audio_codec = obs_output_get_supported_audio_codecs(output);

	if (strcmp(audio_codec, "aac") != 0) {
		const char *id = FindAudioEncoderFromCodec(audio_codec);
		aencoder = obs_audio_encoder_create(id, "test_audio", nullptr, 0, nullptr);
	}

	/* -----------------------------------*/
	/* connect encoders/services/outputs  */

	obs_encoder_update(vencoder, vencoder_settings);
	obs_encoder_update(aencoder, aencoder_settings);
	obs_encoder_set_video(vencoder, obs_get_video());
	obs_encoder_set_audio(aencoder, obs_get_audio());

	obs_output_set_video_encoder(output, vencoder);
	obs_output_set_audio_encoder(output, aencoder, 0);
	obs_output_set_reconnect_settings(output, 0, 0);

	obs_output_set_service(output, service);

	/* -----------------------------------*/
	/* connect signals                    */

	auto on_started = [&]() {
		unique_lock<mutex> lock(m);
		connected = true;
		stopped = false;
		cv.notify_one();
	};

	auto on_stopped = [&]() {
		unique_lock<mutex> lock(m);
		connected = false;
		stopped = true;
		cv.notify_one();
	};

	using on_started_t = decltype(on_started);
	using on_stopped_t = decltype(on_stopped);

	auto pre_on_started = [](void *handler_data, calldata_t *) {
		on_started_t &on_started = *static_cast<on_started_t *>(handler_data);
		on_started();
	};

	auto pre_on_stopped = [](void *handler_data, calldata_t *) {
		on_stopped_t &on_stopped = *static_cast<on_stopped_t *>(handler_data);
		on_stopped();
	};

	signal_handler *sh = obs_output_get_signal_handler(output);
	signal_handler_connect(sh, "start", pre_on_started, &on_started);
	signal_handler_connect(sh, "stop", pre_on_stopped, &on_stopped);

	/* -----------------------------------*/
	/* test servers                       */

	bool success = false;

	for (size_t i = 0; i < servers.size(); i++) {
		auto &server = servers[i];

		connected = false;
		stopped = false;

		int per = int((i + 1) * 100 / servers.size());
		QMetaObject::invokeMethod(this, &AutoConfigTestPage::Progress, per);
		QMetaObject::invokeMethod(this, &AutoConfigTestPage::UpdateMessage,
					  QTStr(TEST_BW_CONNECTING).arg(server.name.c_str()));

		obs_data_set_string(service_settings, "server", server.address.c_str());
		obs_service_update(service, service_settings);

		if (!obs_output_start(output)) {
			continue;
		}

		unique_lock<mutex> ul(m);
		if (cancel) {
			ul.unlock();
			obs_output_force_stop(output);
			return;
		}
		if (!stopped && !connected) {
			cv.wait(ul);
		}
		if (cancel) {
			ul.unlock();
			obs_output_force_stop(output);
			return;
		}
		if (!connected) {
			continue;
		}

		QMetaObject::invokeMethod(this, &AutoConfigTestPage::UpdateMessage,
					  QTStr(TEST_BW_SERVER).arg(server.name.c_str()));

		/* ignore first 2.5 seconds due to possible buffering skewing
		 * the result */
		cv.wait_for(ul, chrono::milliseconds(2500));
		if (stopped) {
			continue;
		}
		if (cancel) {
			ul.unlock();
			obs_output_force_stop(output);
			return;
		}

		/* continue test */
		int start_bytes = (int)obs_output_get_total_bytes(output);
		uint64_t t_start = os_gettime_ns();

		cv.wait_for(ul, chrono::seconds(10));
		if (stopped) {
			continue;
		}
		if (cancel) {
			ul.unlock();
			obs_output_force_stop(output);
			return;
		}

		obs_output_stop(output);
		cv.wait(ul);

		uint64_t total_time = os_gettime_ns() - t_start;
		if (total_time == 0) {
			total_time = 1;
		}

		int total_bytes = (int)obs_output_get_total_bytes(output) - start_bytes;
		uint64_t bitrate =
			util_mul_div64(static_cast<uint64_t>(total_bytes), 8ULL * 1000000000ULL / 1000ULL, total_time);
		if (obs_output_get_frames_dropped(output) || (int)bitrate < (wiz->startingBitrate * 75 / 100)) {
			server.bitrate = (int)bitrate * 70 / 100;
		} else {
			server.bitrate = wiz->startingBitrate;
		}

		server.ms = obs_output_get_connect_time_ms(output);
		success = true;
	}

	if (!success) {
		QMetaObject::invokeMethod(this, &AutoConfigTestPage::Failure, QTStr(TEST_BW_CONNECT_FAIL));
		return;
	}

	int bestBitrate = 0;
	int bestMS = 0x7FFFFFFF;
	string bestServer;
	string bestServerName;

	for (auto &server : servers) {
		bool close = abs(server.bitrate - bestBitrate) < 400;

		if ((!close && server.bitrate > bestBitrate) || (close && server.ms < bestMS)) {
			bestServer = server.address;
			bestServerName = server.name;
			bestBitrate = server.bitrate;
			bestMS = server.ms;
		}
	}

	wiz->server = std::move(bestServer);
	wiz->serverName = std::move(bestServerName);
	wiz->idealBitrate = bestBitrate;

	QMetaObject::invokeMethod(this, &AutoConfigTestPage::NextStage);
}

/* this is used to estimate the lower bitrate limit for a given
 * resolution/fps.  yes, it is a totally arbitrary equation that gets
 * the closest to the expected values */
static long double EstimateBitrateVal(int cx, int cy, int fps_num, int fps_den)
{
	long fps = static_cast<long>((long double)fps_num / (long double)fps_den);
	long double areaVal = pow((long double)(cx * cy), 0.85l);
	return areaVal * sqrt(pow(fps, 1.1l));
}

static long double EstimateMinBitrate(int cx, int cy, int fps_num, int fps_den)
{
	long double val = EstimateBitrateVal(1920, 1080, 60, 1) / 5800.0l;
	return EstimateBitrateVal(cx, cy, fps_num, fps_den) / val;
}

static long double EstimateUpperBitrate(int cx, int cy, int fps_num, int fps_den)
{
	long double val = EstimateBitrateVal(1280, 720, 30, 1) / 3000.0l;
	return EstimateBitrateVal(cx, cy, fps_num, fps_den) / val;
}

struct Result {
	int cx;
	int cy;
	int fps_num;
	int fps_den;

	inline Result(int cx_, int cy_, int fps_num_, int fps_den_)
		: cx(cx_),
		  cy(cy_),
		  fps_num(fps_num_),
		  fps_den(fps_den_)
	{
	}
};

static void CalcBaseRes(int &baseCX, int &baseCY)
{
	const int maxBaseArea = 1920 * 1200;
	const int clipResArea = 1920 * 1080;

	/* if base resolution unusually high, recalculate to a more reasonable
	 * value to start the downscaling at, based upon 1920x1080's area.
	 *
	 * for 16:9 resolutions this will always change the starting value to
	 * 1920x1080 */
	if ((baseCX * baseCY) > maxBaseArea) {
		long double xyAspect = (long double)baseCX / (long double)baseCY;
		baseCY = (int)sqrt((long double)clipResArea / xyAspect);
		baseCX = (int)((long double)baseCY * xyAspect);
	}
}

bool AutoConfigTestPage::TestSoftwareEncoding()
{
	TestMode testMode;
	QMetaObject::invokeMethod(this, &AutoConfigTestPage::UpdateMessage, QStringLiteral(""));

	/* -----------------------------------*/
	/* create obs objects                 */

	OBSEncoderAutoRelease vencoder = obs_video_encoder_create("obs_x264", "test_x264", nullptr, nullptr);
	OBSEncoderAutoRelease aencoder = obs_audio_encoder_create("ffmpeg_aac", "test_aac", nullptr, 0, nullptr);
	OBSOutputAutoRelease output = obs_output_create("null_output", "null", nullptr, nullptr);

	/* -----------------------------------*/
	/* configure settings                 */

	OBSDataAutoRelease aencoder_settings = obs_data_create();
	OBSDataAutoRelease vencoder_settings = obs_data_create();
	obs_data_set_int(aencoder_settings, "bitrate", 32);

	if (wiz->usage.stream) {
		obs_data_set_int(vencoder_settings, "keyint_sec", 2);
		obs_data_set_int(vencoder_settings, "bitrate", wiz->idealBitrate);
		obs_data_set_string(vencoder_settings, "rate_control", "CBR");
		obs_data_set_string(vencoder_settings, "profile", "main");
		obs_data_set_string(vencoder_settings, "preset", "veryfast");
	} else {
		obs_data_set_int(vencoder_settings, "crf", 20);
		obs_data_set_string(vencoder_settings, "rate_control", "CRF");
		obs_data_set_string(vencoder_settings, "profile", "high");
		obs_data_set_string(vencoder_settings, "preset", "veryfast");
	}

	/* -----------------------------------*/
	/* apply settings                     */

	obs_encoder_update(vencoder, vencoder_settings);
	obs_encoder_update(aencoder, aencoder_settings);

	/* -----------------------------------*/
	/* connect encoders/services/outputs  */

	obs_output_set_video_encoder(output, vencoder);
	obs_output_set_audio_encoder(output, aencoder, 0);

	/* -----------------------------------*/
	/* connect signals                    */

	auto on_stopped = [&]() {
		unique_lock<mutex> lock(m);
		cv.notify_one();
	};

	using on_stopped_t = decltype(on_stopped);

	auto pre_on_stopped = [](void *handler_data, calldata_t *) {
		on_stopped_t &on_stopped = *static_cast<on_stopped_t *>(handler_data);
		on_stopped();
	};

	signal_handler *sh = obs_output_get_signal_handler(output);
	signal_handler_connect(sh, "deactivate", pre_on_stopped, &on_stopped);

	/* -----------------------------------*/
	/* calculate starting resolution      */

	int baseCX = wiz->baseResolutionCX;
	int baseCY = wiz->baseResolutionCY;
	CalcBaseRes(baseCX, baseCY);

	/* -----------------------------------*/
	/* calculate starting test rates      */

	int pcores = os_get_physical_cores();
	int lcores = os_get_logical_cores();
	int maxDataRate;
	if (lcores > 8 || pcores > 4) {
		/* superb */
		maxDataRate = 1920 * 1200 * 60 + 1000;

	} else if (lcores > 4 && pcores == 4) {
		/* great */
		maxDataRate = 1920 * 1080 * 60 + 1000;

	} else if (pcores == 4) {
		/* okay */
		maxDataRate = 1920 * 1080 * 30 + 1000;

	} else {
		/* toaster */
		maxDataRate = 960 * 540 * 30 + 1000;
	}

	/* -----------------------------------*/
	/* perform tests                      */

	vector<Result> testResults;
	int i = 0;
	int count = 1;

	auto testRes = [&](int cy, int fps_num, int fps_den, bool force) {
		int per = ++i * 100 / count;
		QMetaObject::invokeMethod(this, &AutoConfigTestPage::Progress, per);

		if (cy > baseCY) {
			return true;
		}

		/* no need for more than 3 tests max */
		if (testResults.size() >= 3) {
			return true;
		}

		if (!fps_num || !fps_den) {
			fps_num = wiz->specificFPSNum;
			fps_den = wiz->specificFPSDen;
		}

		long double fps = ((long double)fps_num / (long double)fps_den);

		int cx = int(((long double)baseCX / (long double)baseCY) * (long double)cy);

		if (!force && wiz->usage.stream) {
			int est = static_cast<int>(EstimateMinBitrate(cx, cy, fps_num, fps_den));
			if (est > wiz->idealBitrate) {
				return true;
			}
		}

		long double rate = (long double)cx * (long double)cy * fps;
		if (!force && rate > maxDataRate) {
			return true;
		}

		testMode.SetVideo(cx, cy, fps_num, fps_den);

		obs_encoder_set_video(vencoder, obs_get_video());
		obs_encoder_set_audio(aencoder, obs_get_audio());
		obs_encoder_update(vencoder, vencoder_settings);

		obs_output_set_media(output, obs_get_video(), obs_get_audio());

		QString cxStr = QString::number(cx);
		QString cyStr = QString::number(cy);

		QString fpsStr = (fps_den > 1) ? QString::number(static_cast<double>(fps), 'f', 2)
					       : QString::number(static_cast<double>(fps), 'g', 2);

		QMetaObject::invokeMethod(this, &AutoConfigTestPage::UpdateMessage,
					  QTStr(TEST_RES_VAL).arg(cxStr, cyStr, fpsStr));

		unique_lock<mutex> ul(m);
		if (cancel) {
			return false;
		}

		if (!obs_output_start(output)) {
			QMetaObject::invokeMethod(this, &AutoConfigTestPage::Failure, QTStr(TEST_RES_FAIL));
			return false;
		}

		cv.wait_for(ul, chrono::seconds(5));

		obs_output_stop(output);
		cv.wait(ul);

		int skipped = (int)video_output_get_skipped_frames(obs_get_video());
		if (force || skipped <= 10) {
			testResults.emplace_back(cx, cy, fps_num, fps_den);
		}

		return !cancel;
	};

	if (wiz->specificFPSNum && wiz->specificFPSDen) {
		count = 7;
		if (!testRes(2160, 0, 0, false)) {
			return false;
		}
		if (!testRes(1440, 0, 0, false)) {
			return false;
		}
		if (!testRes(1080, 0, 0, false)) {
			return false;
		}
		if (!testRes(720, 0, 0, false)) {
			return false;
		}
		if (!testRes(480, 0, 0, false)) {
			return false;
		}
		if (!testRes(360, 0, 0, false)) {
			return false;
		}
		if (!testRes(240, 0, 0, true)) {
			return false;
		}
	} else {
		count = 14;
		if (!testRes(2160, 60, 1, false)) {
			return false;
		}
		if (!testRes(2160, 30, 1, false)) {
			return false;
		}
		if (!testRes(1440, 60, 1, false)) {
			return false;
		}
		if (!testRes(1440, 30, 1, false)) {
			return false;
		}
		if (!testRes(1080, 60, 1, false)) {
			return false;
		}
		if (!testRes(1080, 30, 1, false)) {
			return false;
		}
		if (!testRes(720, 60, 1, false)) {
			return false;
		}
		if (!testRes(720, 30, 1, false)) {
			return false;
		}
		if (!testRes(480, 60, 1, false)) {
			return false;
		}
		if (!testRes(480, 30, 1, false)) {
			return false;
		}
		if (!testRes(360, 60, 1, false)) {
			return false;
		}
		if (!testRes(360, 30, 1, false)) {
			return false;
		}
		if (!testRes(240, 60, 1, false)) {
			return false;
		}
		if (!testRes(240, 30, 1, true)) {
			return false;
		}
	}

	/* -----------------------------------*/
	/* find preferred settings            */

	int minArea = 960 * 540 + 1000;

	if (!wiz->specificFPSNum && wiz->preferHighFPS && testResults.size() > 1) {
		Result &result1 = testResults[0];
		Result &result2 = testResults[1];

		if (result1.fps_num == 30 && result2.fps_num == 60) {
			int nextArea = result2.cx * result2.cy;
			if (nextArea >= minArea) {
				testResults.erase(testResults.begin());
			}
		}
	}

	Result result = testResults.front();
	wiz->idealResolutionCX = result.cx;
	wiz->idealResolutionCY = result.cy;
	wiz->idealFPSNum = result.fps_num;
	wiz->idealFPSDen = result.fps_den;

	long double fUpperBitrate = EstimateUpperBitrate(result.cx, result.cy, result.fps_num, result.fps_den);

	int upperBitrate = int(floor(fUpperBitrate / 50.0l) * 50.0l);

	if (wiz->streamingEncoder != AutoConfig::Encoder::x264) {
		upperBitrate *= 114;
		upperBitrate /= 100;
	}

	if (wiz->testMultitrackVideo && wiz->multitrackVideo.testSuccessful &&
	    !wiz->multitrackVideo.bitrate.has_value()) {
		wiz->multitrackVideo.bitrate = wiz->idealBitrate;
	}

	if (wiz->idealBitrate > upperBitrate) {
		wiz->idealBitrate = upperBitrate;
	}

	return true;
}

void AutoConfigTestPage::FindIdealHardwareResolution()
{
	int baseCX = wiz->baseResolutionCX;
	int baseCY = wiz->baseResolutionCY;
	CalcBaseRes(baseCX, baseCY);

	vector<Result> testResults;

	int pcores = os_get_physical_cores();
	int maxDataRate;
	if (pcores >= 4) {
		maxDataRate = 1920 * 1200 * 60 + 1000;
	} else {
		maxDataRate = 1280 * 720 * 30 + 1000;
	}

	auto testRes = [&](int cy, int fps_num, int fps_den, bool force) {
		if (cy > baseCY) {
			return;
		}

		if (testResults.size() >= 3) {
			return;
		}

		if (!fps_num || !fps_den) {
			fps_num = wiz->specificFPSNum;
			fps_den = wiz->specificFPSDen;
		}

		long double fps = ((long double)fps_num / (long double)fps_den);

		int cx = int(((long double)baseCX / (long double)baseCY) * (long double)cy);

		long double rate = (long double)cx * (long double)cy * fps;
		if (!force && rate > maxDataRate) {
			return;
		}

		AutoConfig::Encoder encType = wiz->streamingEncoder;
		bool nvenc = encType == AutoConfig::Encoder::NVENC;

		int minBitrate = static_cast<int>(EstimateMinBitrate(cx, cy, fps_num, fps_den));

		/* most hardware encoders don't have a good quality to bitrate
		 * ratio, so increase the minimum bitrate estimate for them.
		 * NVENC currently is the exception because of the improvements
		 * its made to its quality in recent generations. */
		if (!nvenc) {
			minBitrate = minBitrate * 114 / 100;
		}

		if (!wiz->usage.stream) {
			force = true;
		}
		if (force || wiz->idealBitrate >= minBitrate) {
			testResults.emplace_back(cx, cy, fps_num, fps_den);
		}
	};

	if (wiz->specificFPSNum && wiz->specificFPSDen) {
		testRes(2160, 0, 0, false);
		testRes(1440, 0, 0, false);
		testRes(1080, 0, 0, false);
		testRes(720, 0, 0, false);
		testRes(480, 0, 0, false);
		testRes(360, 0, 0, false);
		testRes(240, 0, 0, true);
	} else {
		testRes(2160, 60, 1, false);
		testRes(2160, 30, 1, false);
		testRes(1440, 60, 1, false);
		testRes(1440, 30, 1, false);
		testRes(1080, 60, 1, false);
		testRes(1080, 30, 1, false);
		testRes(720, 60, 1, false);
		testRes(720, 30, 1, false);
		testRes(480, 60, 1, false);
		testRes(480, 30, 1, false);
		testRes(360, 60, 1, false);
		testRes(360, 30, 1, false);
		testRes(240, 60, 1, false);
		testRes(240, 30, 1, true);
	}

	int minArea = 960 * 540 + 1000;

	if (!wiz->specificFPSNum && wiz->preferHighFPS && testResults.size() > 1) {
		Result &result1 = testResults[0];
		Result &result2 = testResults[1];

		if (result1.fps_num == 30 && result2.fps_num == 60) {
			int nextArea = result2.cx * result2.cy;
			if (nextArea >= minArea) {
				testResults.erase(testResults.begin());
			}
		}
	}

	Result result = testResults.front();
	wiz->idealResolutionCX = result.cx;
	wiz->idealResolutionCY = result.cy;
	wiz->idealFPSNum = result.fps_num;
	wiz->idealFPSDen = result.fps_den;
}

void AutoConfigTestPage::TestStreamEncoderThread()
{
	wiz->streamingEncoder = AutoConfigPolicy::streamEncoder(wiz->hardware, wiz->preferHardware,
								PlatformNeedsQsvStreamingFallback());
	if (wiz->streamingEncoder != AutoConfig::Encoder::x264) {
		FindIdealHardwareResolution();
	} else if (!TestSoftwareEncoding()) {
		return;
	}

	QMetaObject::invokeMethod(this, &AutoConfigTestPage::NextStage);
}

extern const char *get_simple_output_encoder(const char *encoder);

static OBSOutputAutoRelease autoConfigStartEncoderProbe(const char *name, const char *id, obs_data_t *settings)
{
	OBSEncoderAutoRelease video = obs_video_encoder_create(get_simple_output_encoder(id), name, settings, nullptr);
	OBSEncoderAutoRelease audio = obs_audio_encoder_create("ffmpeg_aac", name, nullptr, 0, nullptr);
	OBSOutputAutoRelease output = obs_output_create("null_output", name, nullptr, nullptr);
	if (!video.Get() || !audio.Get() || !output.Get()) {
		return {};
	}
	obs_encoder_set_video(video, obs_get_video());
	obs_encoder_set_audio(audio, obs_get_audio());
	obs_output_set_video_encoder(output, video);
	obs_output_set_audio_encoder(output, audio, 0);
	if (!obs_output_start(output)) {
		return {};
	}
	return output;
}

static OBSDataAutoRelease autoConfigRecordingProbeSettings(AutoConfigPolicy::Encoder encoder)
{
	OBSDataAutoRelease settings = obs_data_create();
	using AutoConfigPolicy::Encoder;
	if (encoder == Encoder::Apple) {
		obs_data_set_string(settings, "rate_control", "CRF");
		obs_data_set_int(settings, "quality", 50);
	} else {
		obs_data_set_string(settings, "rate_control", "CQP");
		obs_data_set_int(settings, encoder == Encoder::VAAPI ? "qp" : "cqp", 23);
	}
	obs_data_set_string(settings, "profile", "high");
	return settings;
}

AutoConfigTestPage::ProbeResult AutoConfigTestPage::ProbeRecordingEncoder()
{
	TestMode testMode;
	testMode.SetVideo(wiz->idealResolutionCX, wiz->idealResolutionCY, wiz->idealFPSNum, wiz->idealFPSDen);

	OBSDataAutoRelease streamSettings = obs_data_create();
	obs_data_set_string(streamSettings, "rate_control", "CBR");
	obs_data_set_int(streamSettings, "bitrate", wiz->idealBitrate);
	const auto stream = autoConfigStartEncoderProbe("wizard_stream_probe", wiz->GetEncoderId(wiz->streamingEncoder),
							streamSettings);
	if (!stream.Get()) {
		return ProbeResult::StreamFailed;
	}

	// The first output holds its video encoder open while the recording output starts.
	const auto recording = autoConfigStartEncoderProbe("wizard_recording_probe",
							   wiz->GetEncoderId(wiz->recording.encoder),
							   autoConfigRecordingProbeSettings(wiz->recording.encoder));
	return recording.Get() ? ProbeResult::Succeeded : ProbeResult::RecordingFailed;
}

void AutoConfigTestPage::TestRecordingEncoderThread()
{
	using AutoConfigPolicy::Encoder;
	const auto usage = wiz->usage;
	wiz->recording = AutoConfigPolicy::recordingPlan(usage, wiz->hardware, wiz->streamingEncoder);
	if (usage.stream && wiz->recording.encoder != Encoder::Stream) {
		const auto probe = ProbeRecordingEncoder();
		if (probe == ProbeResult::StreamFailed) {
			QMetaObject::invokeMethod(this, &AutoConfigTestPage::Failure, QTStr(TEST_RES_FAIL));
			return;
		}
		wiz->recording = AutoConfigPolicy::recordingPlan(usage, wiz->hardware, wiz->streamingEncoder,
								 /*probeSucceeded=*/probe == ProbeResult::Succeeded);
	} else if (!usage.stream) {
		if (wiz->recording.encoder != Encoder::x264) {
			FindIdealHardwareResolution();
		} else if (!TestSoftwareEncoding()) {
			return;
		}
	}

	QMetaObject::invokeMethod(this, &AutoConfigTestPage::NextStage);
}

static QString autoConfigEncoderName(const char *id)
{
	if (!id || !*id) {
		return QTStr(TEST_STR("Result.NotSet"));
	}
	if (strcmp(id, SIMPLE_ENCODER_X264_LOWCPU) == 0) {
		return QTStr("Basic.Settings.Output.Simple.Encoder.SoftwareLowCPU");
	}
	const char *name = obs_encoder_get_display_name(get_simple_output_encoder(id));
	return QString::fromUtf8(name ? name : id);
}

static QString autoConfigQualityName(const char *id)
{
	if (!id || !*id) {
		return QTStr(TEST_STR("Result.NotSet"));
	}
	const auto key = std::string("Basic.Settings.Output.Simple.RecordingQuality.") + id;
	return QTStr(key.c_str());
}

static QString autoConfigResolution(int64_t width, int64_t height)
{
	return QStringLiteral("%1x%2").arg(width).arg(height);
}

void set_closest_res(int &cx, int &cy, struct obs_service_resolution *res_list, size_t count)
{
	int best_pixel_diff = 0x7FFFFFFF;
	int start_cx = cx;
	int start_cy = cy;

	for (size_t i = 0; i < count; i++) {
		struct obs_service_resolution &res = res_list[i];
		int pixel_cx_diff = abs(start_cx - res.cx);
		int pixel_cy_diff = abs(start_cy - res.cy);
		int pixel_diff = pixel_cx_diff + pixel_cy_diff;

		if (pixel_diff < best_pixel_diff) {
			best_pixel_diff = pixel_diff;
			cx = res.cx;
			cy = res.cy;
		}
	}
}

void AutoConfigTestPage::ApplyServiceLimits()
{
	const char *serverType = wiz->customServer ? "rtmp_custom" : "rtmp_common";

	OBSServiceAutoRelease service = obs_service_create(serverType, "temp_service", nullptr, nullptr);

	OBSDataAutoRelease service_settings = obs_data_create();
	OBSDataAutoRelease vencoder_settings = obs_data_create();

	if (wiz->testMultitrackVideo && wiz->multitrackVideo.testSuccessful &&
	    !wiz->multitrackVideo.bitrate.has_value()) {
		wiz->multitrackVideo.bitrate = wiz->idealBitrate;
	}

	obs_data_set_int(vencoder_settings, "bitrate", wiz->idealBitrate);

	obs_data_set_string(service_settings, "service", wiz->serviceName.c_str());
	obs_service_update(service, service_settings);
	obs_service_apply_encoder_settings(service, vencoder_settings, nullptr);

	BPtr<obs_service_resolution> res_list;
	size_t res_count;
	int maxFPS;
	obs_service_get_supported_resolutions(service, &res_list, &res_count);
	obs_service_get_max_fps(service, &maxFPS);

	if (res_list) {
		set_closest_res(wiz->idealResolutionCX, wiz->idealResolutionCY, res_list, res_count);
	}
	if (maxFPS) {
		double idealFPS = (double)wiz->idealFPSNum / (double)wiz->idealFPSDen;
		if (idealFPS > (double)maxFPS) {
			wiz->idealFPSNum = maxFPS;
			wiz->idealFPSDen = 1;
		}
	}

	wiz->idealBitrate = (int)obs_data_get_int(vencoder_settings, "bitrate");
}

static QString autoConfigServerName(const QString &address, bool customServer)
{
	if (address.isEmpty()) {
		return QTStr(TEST_STR("Result.NotSet"));
	}
	if (!customServer) {
		return address;
	}
	// Custom URLs may contain credentials, stream IDs or keys.
	const QUrl url(address);
	return url.host().isEmpty() ? QTStr("Basic.AutoConfig.StreamPage.Service.Custom")
				    : url.adjusted(QUrl::RemoveUserInfo).authority();
}

void AutoConfigTestPage::AddServiceResults()
{
	using AutoConfigResultsForm::addChange;
	auto *service = OBSBasic::Get()->GetService();
	OBSDataAutoRelease settings = obs_service_get_settings(service);
	const auto notSet = QTStr(TEST_STR("Result.NotSet"));
	const auto custom = QTStr("Basic.AutoConfig.StreamPage.Service.Custom");
	const char *serviceType = obs_service_get_type(service);
	const bool oldCustom = serviceType && strcmp(serviceType, "rtmp_custom") == 0;
	const auto oldService = oldCustom ? custom : QString::fromUtf8(obs_data_get_string(settings, "service"));

	addChange(*results, "Basic.AutoConfig.StreamPage.Service", oldService.isEmpty() ? notSet : oldService,
		  wiz->customServer ? custom : QString::fromStdString(wiz->serviceName));
	addChange(*results, "Basic.AutoConfig.StreamPage.Server",
		  autoConfigServerName(QString::fromUtf8(obs_data_get_string(settings, "server")), oldCustom),
		  autoConfigServerName(QString::fromStdString(wiz->server), wiz->customServer));
	const std::string oldKey = obs_data_get_string(settings, "key");
	const auto newKey = wiz->SaveStreamKey() ? wiz->key : std::string{};
	if (oldKey != newKey) {
		addChange(*results, "Basic.AutoConfig.StreamPage.StreamKey",
			  oldKey.empty() ? notSet : QTStr(TEST_STR("Result.SavedKey")),
			  newKey.empty() ? notSet : QTStr(TEST_STR("Result.NewKey")));
	}
}

void AutoConfigTestPage::AddStreamingResults()
{
	using AutoConfigResultsForm::addChange;
	auto *config = OBSBasic::Get()->Config();
	AddServiceResults();
	addChange(*results, "Basic.Settings.Output.VideoBitrate",
		  QString::number(config_get_int(config, "SimpleOutput", "VBitrate")),
		  QString::number(wiz->idealBitrate));
	addChange(*results, TEST_RESULT_SE,
		  autoConfigEncoderName(config_get_string(config, "SimpleOutput", "StreamEncoder")),
		  autoConfigEncoderName(wiz->GetEncoderId(wiz->streamingEncoder)));
	if (config_get_bool(config, "SimpleOutput", "UseAdvanced")) {
		addChange(*results, "Basic.Settings.Output.Advanced", QTStr("Yes"), QTStr("No"));
	}
}

void AutoConfigTestPage::AddMultitrackResults()
{
	using AutoConfigResultsForm::addChange;
	auto *config = OBSBasic::Get()->Config();
	const auto &multitrack = wiz->multitrackVideo;
	const auto yesNo = [](bool enabled) {
		return enabled ? QTStr("Yes") : QTStr("No");
	};
	addChange(*results, "Basic.Settings.Stream.MultitrackVideoLabel",
		  yesNo(config_get_bool(config, "Stream1", "EnableMultitrackVideo")), yesNo(multitrack.testSuccessful));

	const auto automatic = QTStr("Automatic");
	const auto target = "MultitrackVideoTargetBitrate";
	if (multitrack.targetBitrate || config_has_user_value(config, "Stream1", target)) {
		addChange(*results, TEST_STR("Result.MultitrackTargetBitrate"),
			  config_has_user_value(config, "Stream1", target)
				  ? QString::number(config_get_int(config, "Stream1", target))
				  : automatic,
			  multitrack.targetBitrate ? QString::number(*multitrack.targetBitrate) : automatic);
	}

	if (multitrack.bitrate) {
		const auto maximum = "MultitrackVideoMaximumAggregateBitrate";
		addChange(*results, "Basic.Settings.Stream.MultitrackVideoMaximumAggregateBitrate",
			  config_get_bool(config, "Stream1", "MultitrackVideoMaximumAggregateBitrateAuto")
				  ? automatic
				  : QString::number(config_get_int(config, "Stream1", maximum)),
			  wiz->AutomaticAggregateBitrate() ? automatic : QString::number(*multitrack.bitrate));
	}
	if (multitrack.testSuccessful) {
		auto *notice = new QLabel(QTStr(TEST_STR("Result.MultitrackFallback")));
		notice->setWordWrap(true);
		results->addRow(notice);
	}
}

void AutoConfigTestPage::AddRecordingResults(AutoConfigPolicy::SavePlan plan)
{
	using namespace AutoConfigResultsForm;
	auto *config = OBSBasic::Get()->Config();
	if (plan.recordingEncoder) {
		addChange(*results, TEST_RESULT_RE,
			  autoConfigEncoderName(config_get_string(config, "SimpleOutput", "RecEncoder")),
			  autoConfigEncoderName(wiz->GetEncoderId(wiz->recording.encoder)));
	}
	if (plan.recordingQuality) {
		addChange(*results, "Basic.Settings.Output.Simple.RecordingQuality",
			  autoConfigQualityName(config_get_string(config, "SimpleOutput", "RecQuality")),
			  autoConfigQualityName(wiz->RecordingQualityId()));
	}
	showRecordingProbeResult(*results, wiz->recording);
}

void AutoConfigTestPage::AddLatencyResults()
{
	using namespace AutoConfigPolicy;
	auto *config = qobject_cast<AutoConfig *>(wizard());
	auto *profile = OBSBasic::Get()->Config();
	auto *user = App()->GetUserConfig();

	AutoConfigResultsForm::showLatencyChanges(
		*ui, *results, config->SavePlan(true), config->lowLatency,
		config->CurrentOutputMode() == OutputMode::Advanced,
		[profile, user](LatencyScope scope, const char *section, const char *key) {
			return config_get_bool(scope == LatencyScope::User ? user : profile, section, key);
		});
}

void AutoConfigTestPage::FinalizeResults()
{
	using AutoConfigPolicy::OutputMode;
	using namespace AutoConfigResultsForm;
	ui->stackedWidget->setCurrentIndex(1);
	setSubTitle(QTStr(SUBTITLE_COMPLETE));

	auto *config = OBSBasic::Get()->Config();
	const auto mode = wiz->CurrentOutputMode();
	const char *rawMode = config_get_string(config, "Output", "Mode");
	auto currentMode = rawMode && *rawMode ? QString::fromUtf8(rawMode) : QTStr(TEST_STR("Result.NotSet"));
	if (mode == OutputMode::Advanced) {
		currentMode = QTStr("Basic.Settings.Output.Mode.Adv");
	}
	const auto plan = wiz->SavePlan(false);
	showOutputMode(*ui, *results, mode, currentMode, plan.stream || plan.recordingQuality);

	if (plan.stream) {
		AddStreamingResults();
		AddMultitrackResults();
		AddLatencyResults();
	}
	AddRecordingResults(plan);

	addChange(*results, "Basic.Settings.Video.BaseResolution",
		  autoConfigResolution(config_get_int(config, "Video", "BaseCX"),
				       config_get_int(config, "Video", "BaseCY")),
		  autoConfigResolution(wiz->baseResolutionCX, wiz->baseResolutionCY));
	addChange(*results, "Basic.Settings.Video.ScaledResolution",
		  autoConfigResolution(config_get_int(config, "Video", "OutputCX"),
				       config_get_int(config, "Video", "OutputCY")),
		  autoConfigResolution(wiz->idealResolutionCX, wiz->idealResolutionCY));
	if (plan.fps) {
		addChange(*results, "Basic.Settings.Video.FPS", wiz->CurrentFps(), QString::number(wiz->idealFPSNum));
	}
}

#define STARTING_SEPARATOR "\n==== Auto-config wizard testing commencing ======\n"
#define STOPPING_SEPARATOR "\n==== Auto-config wizard testing stopping ========\n"

void AutoConfigTestPage::NextStage()
{
	if (testThread.joinable()) {
		testThread.join();
	}
	if (cancel) {
		return;
	}

	ui->subProgressLabel->setText(QString());
	if (stage == Stage::Starting && !started) {
		blog(LOG_INFO, STARTING_SEPARATOR);
		started = true;
	}
	if (stage == Stage::StreamEncoder) {
		ApplyServiceLimits();
	}

	stage = AutoConfigPolicy::nextStage(stage, wiz->usage, wiz->bandwidthTest);
	switch (stage) {
	case Stage::BandwidthTest:
		StartBandwidthStage();
		break;
	case Stage::StreamEncoder:
		StartStreamEncoderStage();
		break;
	case Stage::RecordingEncoder:
		StartRecordingEncoderStage();
		break;
	case Stage::Finished:
		FinalizeResults();
		emit completeChanged();
		break;
	case Stage::Starting:
		break;
	}
}

void AutoConfigTestPage::UpdateMessage(QString message)
{
	ui->subProgressLabel->setText(message);
}

void AutoConfigTestPage::Failure(QString message)
{
	ui->errorLabel->setText(message);
	ui->stackedWidget->setCurrentIndex(2);
}

void AutoConfigTestPage::Progress(int percentage)
{
	ui->progressBar->setValue(percentage);
}

AutoConfigTestPage::AutoConfigTestPage(QWidget *parent) : QWizardPage(parent), ui(new Ui_AutoConfigTestPage)
{
	ui->setupUi(this);
	setTitle(QTStr("Basic.AutoConfig.TestPage"));
	setSubTitle(QTStr(SUBTITLE_TESTING));
	setCommitPage(true);
}

AutoConfigTestPage::~AutoConfigTestPage()
{
	if (testThread.joinable()) {
		{
			unique_lock<mutex> ul(m);
			cancel = true;
			cv.notify_one();
		}
		testThread.join();
	}

	if (started) {
		blog(LOG_INFO, STOPPING_SEPARATOR);
	}
}

void AutoConfigTestPage::initializePage()
{
	if (wiz->usage.virtualCamera) {
		wiz->idealResolutionCX = wiz->baseResolutionCX;
		wiz->idealResolutionCY = wiz->baseResolutionCY;
		wiz->idealFPSNum = 30;
		wiz->idealFPSDen = 1;
		stage = Stage::Finished;
	} else {
		stage = Stage::Starting;
	}

	setSubTitle(QTStr(SUBTITLE_TESTING));
	wiz->recording = {};
	wiz->streamingEncoder = AutoConfig::Encoder::x264;
	cancel = false;
	DeleteLayout(results);
	results = new QFormLayout();
	results->setContentsMargins(0, 0, 0, 0);
	results->setRowWrapPolicy(QFormLayout::WrapLongRows);
	ui->finishPageLayout->insertLayout(3, results);
	ui->stackedWidget->setCurrentIndex(0);
	NextStage();
}

void AutoConfigTestPage::cleanupPage()
{
	if (testThread.joinable()) {
		{
			unique_lock<mutex> ul(m);
			cancel = true;
			cv.notify_one();
		}
		testThread.join();
	}
}

bool AutoConfigTestPage::isComplete() const
{
	return stage == Stage::Finished;
}

int AutoConfigTestPage::nextId() const
{
	return -1;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef TEST_STR
#undef SUBTITLE_TESTING
#undef SUBTITLE_COMPLETE
#undef TEST_BW
#undef TEST_BW_NO_OUTPUT
#undef TEST_BW_CONNECTING
#undef TEST_BW_CONNECT_FAIL
#undef TEST_BW_SERVER
#undef TEST_RES_VAL
#undef TEST_RES_FAIL
#undef TEST_SE
#undef TEST_RE
#undef TEST_RESULT_SE
#undef TEST_RESULT_RE
#undef wiz
#undef STARTING_SEPARATOR
#undef STOPPING_SEPARATOR
