#include "plugins/obs-webrtc/build/obs-webrtc.pch.hpp"

/*
 * Sets the maximum size for a video fragment. Effective range is
 * 576-1470, with a lower value equating to more packets created,
 * but also better network compatability.
 */
static uint16_t MAX_VIDEO_FRAGMENT_SIZE = 1200;

const int signaling_media_id_length = 16;
const char signaling_media_id_valid_char[] = "0123456789"
					     "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
					     "abcdefghijklmnopqrstuvwxyz";

const std::string user_agent = generate_user_agent();

const char *audio_mid = "0";
const uint8_t audio_payload_type = 111;

const char *video_mid = "1";
const uint8_t video_payload_type = 96;

// ~3 seconds of 8.5 Megabit video
const int video_nack_buffer_size = 4000;

const std::string rtpHeaderExtUriMid = "urn:ietf:params:rtp-hdrext:sdes:mid";
const std::string rtpHeaderExtUriRid = "urn:ietf:params:rtp-hdrext:sdes:rtp-stream-id";

WHIPOutput::WHIPOutput(obs_data_t *, obs_output_t *output)
	: output(output),
	  endpoint_url(),
	  bearer_token(),
	  resource_url(),
	  running(false),
	  start_stop_mutex(),
	  start_stop_thread(),
	  tracks_mutex(),
	  base_ssrc(generate_random_u32()),
	  peer_connection(nullptr),
	  audio_track(nullptr),
	  video_track(nullptr),
	  send_queue(),
	  total_bytes_sent(0),
	  dropped_frames(0),
	  dropped_log_count(0),
	  connect_time_ms(0),
	  start_time_ns(0),
	  audio_rtp_clock()
{
}

WHIPOutput::~WHIPOutput()
{
	Stop();

	std::lock_guard<std::mutex> l(start_stop_mutex);
	if (start_stop_thread.joinable()) {
		start_stop_thread.join();
	}
	send_queue.Stop(false);
}

bool WHIPOutput::Start()
{
	std::lock_guard<std::mutex> l(start_stop_mutex);

	if (start_stop_thread.joinable()) {
		start_stop_thread.join();
	}

	{
		std::lock_guard<std::mutex> tl(tracks_mutex);
		videoLayerStates.clear();
		for (uint32_t idx = 0; idx < MAX_OUTPUT_VIDEO_ENCODERS; idx++) {
			auto encoder = obs_output_get_video_encoder2(output, idx);
			if (encoder == nullptr) {
				break;
			}

			auto v = std::make_shared<videoLayerState>();
			// base_ssrc is ssrc for audio track. We do `+ 1` for the video, then idx for each Simulcast layer.
			v->ssrc = base_ssrc + 1 + idx;
			v->rid = std::to_string(idx);
			videoLayerStates[encoder] = v;
		}
	}

	if (!obs_output_can_begin_data_capture(output, 0)) {
		std::lock_guard<std::mutex> tl(tracks_mutex);
		videoLayerStates.clear();
		return false;
	}
	if (!obs_output_initialize_encoders(output, 0)) {
		std::lock_guard<std::mutex> tl(tracks_mutex);
		videoLayerStates.clear();
		return false;
	}

	start_stop_thread = std::thread(&WHIPOutput::StartThread, this);

	return true;
}

void WHIPOutput::StopAt(uint64_t ts)
{
	/* Data() ends the stream at the first packet past the stop time. */
	if (!stream_stop.Request(ts)) {
		Stop();
	}
}

bool WHIPOutput::Stop(bool signal)
{
	const bool pending = stream_stop.Cancel();
	signal = signal || pending;

	std::lock_guard<std::mutex> l(start_stop_mutex);
	if (start_stop_thread.joinable()) {
		start_stop_thread.join();
	}

	start_stop_thread = std::thread(&WHIPOutput::StopThread, this, signal);
	return pending;
}

void WHIPOutput::Data(struct encoder_packet *packet)
{
	if (!packet) {
		if (!Stop(false)) {
			obs_output_signal_stop(output, OBS_OUTPUT_ENCODE_ERROR);
		}
		return;
	}

	switch (stream_stop.Packet(*packet)) {
	case WHIPStopAction::Send:
		break;
	case WHIPStopAction::Skip:
		return;
	case WHIPStopAction::End:
		Stop(true);
		return;
	}

	WHIPPacketMeta meta = {};
	bool missing_video_layer = false;
	bool ready_to_enqueue = false;

	{
		std::lock_guard<std::mutex> tl(tracks_mutex);
		if (audio_track && audio_sr_reporter && packet->type == OBS_ENCODER_AUDIO) {
			meta.timestamp = whip_rtp_clock_next(&audio_rtp_clock, packet->dts_usec,
							     audio_sr_reporter->rtpConfig->clockRate);
			meta.is_video = false;
			meta.track = audio_track;
			meta.sr_reporter = audio_sr_reporter;
			ready_to_enqueue = true;
		} else if (video_track && video_sr_reporter && packet->type == OBS_ENCODER_VIDEO) {
			auto it = videoLayerStates.find(packet->encoder);
			if (it == videoLayerStates.end() || it->second == nullptr) {
				missing_video_layer = true;
			} else {
				auto rtp_config = video_sr_reporter->rtpConfig;
				meta.layer_state = it->second;
				meta.timestamp = whip_rtp_clock_next(&meta.layer_state->rtpClock, packet->dts_usec,
								     rtp_config->clockRate);
				meta.is_video = true;
				meta.track = video_track;
				meta.sr_reporter = video_sr_reporter;
				ready_to_enqueue = true;
			}
		}
	}

	if (missing_video_layer) {
		if (!Stop(false)) {
			obs_output_signal_stop(output, OBS_OUTPUT_ENCODE_ERROR);
		}
		return;
	}

	if (!ready_to_enqueue) {
		return;
	}

	const WHIPSendEnqueueResult result = send_queue.Enqueue(packet, std::move(meta));
	if (result == WHIPSendEnqueueResult::DroppedFull) {
		if (packet->type == OBS_ENCODER_VIDEO) {
			dropped_frames.fetch_add(1, std::memory_order_relaxed);
		}
		const size_t drops = dropped_log_count.fetch_add(1, std::memory_order_relaxed) + 1;
		if (drops == 1 || (drops % 100) == 0) {
			do_log(LOG_WARNING, "WHIP send queue full; dropped %zu packet(s)", drops);
		}
	}
}

void WHIPOutput::ConfigureAudioTrack(std::string media_stream_id, std::string cname)
{
	if (!obs_output_get_audio_encoder(output, 0)) {
		do_log(LOG_DEBUG, "Not configuring audio track: Audio encoder not assigned");
		return;
	}

	auto media_stream_track_id = std::string(media_stream_id + "-audio");

	uint32_t ssrc = base_ssrc;

	rtc::Description::Audio audio_description(audio_mid, rtc::Description::Direction::SendOnly);
	audio_description.addOpusCodec(audio_payload_type);
	audio_description.addSSRC(ssrc, cname, media_stream_id, media_stream_track_id);
	audio_track = peer_connection->addTrack(audio_description);

	auto rtp_config = std::make_shared<rtc::RtpPacketizationConfig>(ssrc, cname, audio_payload_type,
									rtc::OpusRtpPacketizer::DefaultClockRate);
	auto packetizer = std::make_shared<rtc::OpusRtpPacketizer>(rtp_config);
	audio_sr_reporter = std::make_shared<rtc::RtcpSrReporter>(rtp_config);
	auto nack_responder = std::make_shared<rtc::RtcpNackResponder>();

	packetizer->addToChain(audio_sr_reporter);
	packetizer->addToChain(nack_responder);
	audio_track->setMediaHandler(packetizer);

	// Audio RTP timestamps start from the random value libdatachannel picked
	audio_rtp_clock = {};
	audio_rtp_clock.start = rtp_config->timestamp;
}

void WHIPOutput::ConfigureVideoTrack(std::string media_stream_id, std::string cname)
{
	if (!obs_output_get_video_encoder(output)) {
		do_log(LOG_DEBUG, "Not configuring video track: Video encoder not assigned");
		return;
	}

	auto media_stream_track_id = std::string(media_stream_id + "-video");
	std::shared_ptr<rtc::RtpPacketizer> packetizer;

	// More predictable SSRC values between audio and video
	uint32_t ssrc = base_ssrc + 1;

	rtc::Description::Video video_description(video_mid, rtc::Description::Direction::SendOnly);
	video_description.addSSRC(ssrc, cname, media_stream_id, media_stream_track_id);

	video_description.addExtMap(rtc::Description::Entry::ExtMap(1, rtpHeaderExtUriMid));
	video_description.addExtMap(rtc::Description::Entry::ExtMap(2, rtpHeaderExtUriRid));

	if (videoLayerStates.size() >= 2) {
		std::vector<std::pair<int, std::string>> sortedRids;

		for (const auto &[encoder, state] : videoLayerStates) {
			sortedRids.push_back({std::stoi(state->rid), state->rid});
		}

		std::sort(sortedRids.begin(), sortedRids.end(),
			  [](const auto &a, const auto &b) { return a.first < b.first; });

		for (const auto &[_, rid] : sortedRids) {
			video_description.addRid(rid);
		}
	}

	auto rtp_config = std::make_shared<rtc::RtpPacketizationConfig>(ssrc, cname, video_payload_type,
#if RTC_VERSION_MAJOR == 0 && RTC_VERSION_MINOR > 22 || RTC_VERSION_MAJOR > 0
									rtc::H264RtpPacketizer::ClockRate);
#else
									rtc::H264RtpPacketizer::defaultClockRate);
#endif

	rtp_config->midId = 1;
	rtp_config->ridId = 2;
	rtp_config->mid = video_mid;

	const obs_encoder_t *encoder = obs_output_get_video_encoder2(output, 0);
	if (!encoder) {
		return;
	}

	OBSDataAutoRelease settings = obs_encoder_get_settings(encoder);
	auto video_bitrate = (int)obs_data_get_int(settings, "bitrate");

	const char *codec = obs_encoder_get_codec(encoder);
	if (strcmp("h264", codec) == 0) {
		video_description.addH264Codec(video_payload_type);
		packetizer = std::make_shared<rtc::H264RtpPacketizer>(rtc::H264RtpPacketizer::Separator::StartSequence,
								      rtp_config, MAX_VIDEO_FRAGMENT_SIZE);
#ifdef ENABLE_HEVC
	} else if (strcmp("hevc", codec) == 0) {
		video_description.addH265Codec(video_payload_type);
		packetizer = std::make_shared<rtc::H265RtpPacketizer>(rtc::H265RtpPacketizer::Separator::StartSequence,
								      rtp_config, MAX_VIDEO_FRAGMENT_SIZE);
#endif
	} else if (strcmp("av1", codec) == 0) {
		video_description.addAV1Codec(video_payload_type);
		packetizer = std::make_shared<rtc::AV1RtpPacketizer>(rtc::AV1RtpPacketizer::Packetization::TemporalUnit,
								     rtp_config, MAX_VIDEO_FRAGMENT_SIZE);
	} else {
		do_log(LOG_ERROR, "Video codec not supported: %s", codec);
		return;
	}

	video_sr_reporter = std::make_shared<rtc::RtcpSrReporter>(rtp_config);
	packetizer->addToChain(video_sr_reporter);
	packetizer->addToChain(std::make_shared<rtc::RtcpNackResponder>(video_nack_buffer_size));

	if (video_bitrate != 0) {
		packetizer->addToChain(std::make_shared<rtc::PacingHandler>(static_cast<double>(video_bitrate * 10000),
									    std::chrono::milliseconds(5)));
	}

	video_track = peer_connection->addTrack(video_description);
	video_track->setMediaHandler(packetizer);
}

/**
 * @brief Store connect info provided by the service.
 *
 * @return bool
 */
bool WHIPOutput::Init()
{
	obs_service_t *service = obs_output_get_service(output);
	if (!service) {
		obs_output_signal_stop(output, OBS_OUTPUT_ERROR);
		return false;
	}

	endpoint_url = obs_service_get_connect_info(service, OBS_SERVICE_CONNECT_INFO_SERVER_URL);
	if (endpoint_url.empty()) {
		obs_output_signal_stop(output, OBS_OUTPUT_BAD_PATH);
		return false;
	}

	bearer_token = obs_service_get_connect_info(service, OBS_SERVICE_CONNECT_INFO_BEARER_TOKEN);

	return true;
}

/**
 * @brief Set up the PeerConnection and media tracks.
 *
 * @return bool
 */
bool WHIPOutput::Setup()
{
	rtc::Configuration cfg;

#if RTC_VERSION_MAJOR == 0 && RTC_VERSION_MINOR > 20 || RTC_VERSION_MAJOR > 0
	cfg.disableAutoGathering = true;
#endif

	peer_connection = std::make_shared<rtc::PeerConnection>(cfg);

	peer_connection->onStateChange([this](rtc::PeerConnection::State state) {
		switch (state) {
		case rtc::PeerConnection::State::New:
			do_log(LOG_INFO, "PeerConnection state is now: New");
			break;
		case rtc::PeerConnection::State::Connecting:
			do_log(LOG_INFO, "PeerConnection state is now: Connecting");
			start_time_ns = static_cast<int64_t>(os_gettime_ns());
			break;
		case rtc::PeerConnection::State::Connected:
			do_log(LOG_INFO, "PeerConnection state is now: Connected");
			connect_time_ms =
				static_cast<int>((static_cast<int64_t>(os_gettime_ns()) - start_time_ns) / 1000000);
			do_log(LOG_INFO, "Connect time: %dms", connect_time_ms.load());
			break;
		case rtc::PeerConnection::State::Disconnected:
			do_log(LOG_INFO, "PeerConnection state is now: Disconnected");
			if (!Stop(false)) {
				obs_output_signal_stop(output, OBS_OUTPUT_DISCONNECTED);
			}
			break;
		case rtc::PeerConnection::State::Failed:
			do_log(LOG_INFO, "PeerConnection state is now: Failed");
			if (!Stop(false)) {
				obs_output_signal_stop(output, OBS_OUTPUT_ERROR);
			}
			break;
		case rtc::PeerConnection::State::Closed:
			do_log(LOG_INFO, "PeerConnection state is now: Closed");
			break;
		}
	});

	std::string media_stream_id, cname;
	media_stream_id.reserve(signaling_media_id_length);
	cname.reserve(signaling_media_id_length);

	for (int i = 0; i < signaling_media_id_length; ++i) {
		const size_t valid_char_count = sizeof(signaling_media_id_valid_char) - 1;

		media_stream_id += signaling_media_id_valid_char[static_cast<size_t>(rand()) % valid_char_count];

		cname += signaling_media_id_valid_char[static_cast<size_t>(rand()) % valid_char_count];
	}

	ConfigureAudioTrack(media_stream_id, cname);
	ConfigureVideoTrack(media_stream_id, cname);

	peer_connection->setLocalDescription();

	return true;
}

// Given a Link header extract URL/Username/Credential and create rtc::IceServer
// (the parsing is in whip-link-header.h).
void WHIPOutput::ParseLinkHeader(std::string val, std::vector<rtc::IceServer> &iceServers)
{
	auto [url, username, password] = whip_parse_link_header(val);

	try {
		auto iceServer = rtc::IceServer(url);
		iceServer.username = username;
		iceServer.password = password;
		iceServers.push_back(iceServer);
	} catch (const std::invalid_argument &err) {
		do_log(LOG_WARNING, "Failed to construct ICE Server from %s: %s", val.c_str(), err.what());
	}
}

bool WHIPOutput::Connect()
{
	struct curl_slist *headers = NULL;
	headers = curl_slist_append(headers, "Content-Type: application/sdp");
	if (!bearer_token.empty()) {
		auto bearer_token_header = std::string("Authorization: Bearer ") + bearer_token;
		headers = curl_slist_append(headers, bearer_token_header.c_str());
	}

	std::string read_buffer;
	std::vector<std::string> http_headers;

	auto offer_sdp = std::string(peer_connection->localDescription().value());

#ifdef DEBUG_SDP
	do_log(LOG_DEBUG, "Offer SDP:\n%s", offer_sdp.c_str());
#endif

	// Add user-agent to our requests
	headers = curl_slist_append(headers, user_agent.c_str());

	char error_buffer[CURL_ERROR_SIZE] = {};

	CURL *c = curl_easy_init();
	curl_easy_setopt(c, CURLOPT_WRITEFUNCTION, curl_writefunction);
	curl_easy_setopt(c, CURLOPT_WRITEDATA, (void *)&read_buffer);
	curl_easy_setopt(c, CURLOPT_HEADERFUNCTION, curl_header_function);
	curl_easy_setopt(c, CURLOPT_HEADERDATA, (void *)&http_headers);
	curl_easy_setopt(c, CURLOPT_HTTPHEADER, headers);
	curl_easy_setopt(c, CURLOPT_URL, endpoint_url.c_str());
	curl_easy_setopt(c, CURLOPT_POST, 1L);
	curl_easy_setopt(c, CURLOPT_COPYPOSTFIELDS, offer_sdp.c_str());
	curl_easy_setopt(c, CURLOPT_TIMEOUT, 8L);
	curl_easy_setopt(c, CURLOPT_FOLLOWLOCATION, 1L);
	curl_easy_setopt(c, CURLOPT_UNRESTRICTED_AUTH, 1L);
	curl_easy_setopt(c, CURLOPT_ERRORBUFFER, error_buffer);

	auto doCleanup = [&](bool connectFailed) {
		curl_easy_cleanup(c);
		curl_slist_free_all(headers);
		if (connectFailed) {
			obs_output_signal_stop(output, OBS_OUTPUT_CONNECT_FAILED);
		}
	};

	auto displayError = [&](const char *what, const char *errorMessage) {
		struct dstr error_message;
		dstr_init_copy(&error_message, obs_module_text(errorMessage));
		dstr_replace(&error_message, "%1", what);
		obs_output_set_last_error(output, error_message.array);
		dstr_free(&error_message);
	};

	CURLcode res = curl_easy_perform(c);
	if (res != CURLE_OK) {
		do_log(LOG_ERROR, "Connect failed: %s", error_buffer[0] ? error_buffer : curl_easy_strerror(res));
		doCleanup(true);
		return false;
	}

	long response_code;
	curl_easy_getinfo(c, CURLINFO_RESPONSE_CODE, &response_code);
	if (response_code != 201) {
		do_log(LOG_ERROR, "Connect failed: HTTP endpoint returned response code %ld", response_code);
		doCleanup(false);
		obs_output_signal_stop(output, OBS_OUTPUT_INVALID_STREAM);
		return false;
	}

	if (read_buffer.empty()) {
		do_log(LOG_ERROR, "Connect failed: No data returned from HTTP endpoint request");
		doCleanup(true);
		return false;
	}

	long redirect_count = 0;
	curl_easy_getinfo(c, CURLINFO_REDIRECT_COUNT, &redirect_count);

	std::string last_location_header;
	size_t location_header_count = 0;
	for (auto &http_header : http_headers) {
		auto value = value_for_header("location", http_header);
		if (value.empty()) {
			continue;
		}

		location_header_count++;
		last_location_header = value;
	}

	if (location_header_count < static_cast<size_t>(redirect_count) + 1) {
		do_log(LOG_ERROR, "WHIP server did not provide a resource URL via the Location header");
		doCleanup(true);
		return false;
	}

	CURLU *url_builder = curl_url();

	// Parse Link headers to extract STUN/TURN server configuration URLs
	std::vector<rtc::IceServer> iceServers;
	for (auto &http_header : http_headers) {
		auto value = value_for_header("link", http_header);
		if (value.empty()) {
			continue;
		}

		// Parse multiple links separated by ','
		for (auto end = value.find(","); end != std::string::npos; end = value.find(",")) {
			this->ParseLinkHeader(value.substr(0, end), iceServers);
			value = value.substr(end + 1);
		}
		this->ParseLinkHeader(value, iceServers);
	}

	// If Location header doesn't start with `http` it is a relative URL.
	// Construct a absolute URL using the host of the effective URL
	if (last_location_header.find("http") != 0) {
		char *effective_url = nullptr;
		curl_easy_getinfo(c, CURLINFO_EFFECTIVE_URL, &effective_url);
		if (effective_url == nullptr) {
			do_log(LOG_ERROR, "Failed to build Resource URL");
			doCleanup(true);
			return false;
		}

		curl_url_set(url_builder, CURLUPART_URL, effective_url, 0);
		curl_url_set(url_builder, CURLUPART_PATH, last_location_header.c_str(), 0);
		curl_url_set(url_builder, CURLUPART_QUERY, "", 0);
	} else {
		curl_url_set(url_builder, CURLUPART_URL, last_location_header.c_str(), 0);
	}

	char *url = nullptr;
	CURLUcode rc = curl_url_get(url_builder, CURLUPART_URL, &url, CURLU_NO_DEFAULT_PORT);
	if (rc) {
		do_log(LOG_ERROR, "WHIP server provided a invalid resource URL via the Location header");
		doCleanup(true);
		return false;
	}

	resource_url = url;
	curl_free(url);
	do_log(LOG_DEBUG, "WHIP Resource URL is: %s", resource_url.c_str());
	curl_url_cleanup(url_builder);

#ifdef DEBUG_SDP
	do_log(LOG_DEBUG, "Answer SDP:\n%s", read_buffer.c_str());
#endif

	auto response = std::string(read_buffer);
	response.erase(0, response.find("v=0"));

	// If we are sending multiple layers assert that the remote accepted them all
	if (videoLayerStates.size() != 1) {
		auto layersAccepted = simulcast_layers_in_answer(response);
		if (videoLayerStates.size() != layersAccepted) {
			do_log(LOG_ERROR, "WHIP only accepted %lu layers", layersAccepted);
			displayError(std::to_string(layersAccepted).c_str(), "Error.SimulcastLayersRejected");
			doCleanup(true);
			return false;
		}
	}

	rtc::Description answer(response, "answer");
	try {
		peer_connection->setRemoteDescription(answer);
	} catch (const std::invalid_argument &err) {
		do_log(LOG_ERROR, "WHIP server responded with invalid SDP: %s", err.what());
		doCleanup(true);
		struct dstr error_message;
		dstr_init_copy(&error_message, obs_module_text("Error.InvalidSDP"));
		dstr_replace(&error_message, "%1", err.what());
		obs_output_set_last_error(output, error_message.array);
		dstr_free(&error_message);
		return false;
	} catch (const std::exception &err) {
		do_log(LOG_ERROR, "Failed to set remote description: %s", err.what());
		doCleanup(true);
		struct dstr error_message;
		dstr_init_copy(&error_message, obs_module_text("Error.NoRemoteDescription"));
		dstr_replace(&error_message, "%1", err.what());
		obs_output_set_last_error(output, error_message.array);
		dstr_free(&error_message);
		return false;
	}
	doCleanup(false);

#if RTC_VERSION_MAJOR == 0 && RTC_VERSION_MINOR > 20 || RTC_VERSION_MAJOR > 0
	peer_connection->gatherLocalCandidates(iceServers);
#endif

	return true;
}

void WHIPOutput::StartThread()
{
	if (!Init()) {
		return;
	}

	if (!Setup()) {
		return;
	}

	if (!Connect()) {
		std::shared_ptr<rtc::PeerConnection> local_pc;
		{
			std::lock_guard<std::mutex> tl(tracks_mutex);
			local_pc = std::move(peer_connection);
			audio_track = nullptr;
			video_track = nullptr;
			audio_sr_reporter = nullptr;
			video_sr_reporter = nullptr;
			videoLayerStates.clear();
		}
		if (local_pc != nullptr) {
			local_pc->close();
		}
		return;
	}

	auto send_fn = [this](const struct encoder_packet &pkt, WHIPPacketMeta &meta) -> WHIPSendOutcome {
		if (meta.is_video && meta.layer_state && meta.sr_reporter) {
			auto rtp_config = meta.sr_reporter->rtpConfig;
			rtp_config->sequenceNumber = meta.layer_state->sequenceNumber;
			rtp_config->ssrc = meta.layer_state->ssrc;
			rtp_config->rid = meta.layer_state->rid;

			WHIPSendOutcome outcome =
				Send(pkt.data, pkt.size, meta.timestamp, meta.track, meta.sr_reporter);

			meta.layer_state->sequenceNumber = rtp_config->sequenceNumber;
			return outcome;
		}
		return Send(pkt.data, pkt.size, meta.timestamp, meta.track, meta.sr_reporter);
	};

	auto error_fn = [this](const std::string &error, bool) {
		do_log(LOG_ERROR, "error: %s ", error.c_str());
	};

	if (!send_queue.Start(std::move(send_fn), std::move(error_fn))) {
		std::shared_ptr<rtc::PeerConnection> local_pc;
		{
			std::lock_guard<std::mutex> tl(tracks_mutex);
			local_pc = std::move(peer_connection);
			audio_track = nullptr;
			video_track = nullptr;
			audio_sr_reporter = nullptr;
			video_sr_reporter = nullptr;
			videoLayerStates.clear();
		}
		if (local_pc != nullptr) {
			local_pc->close();
		}
		SendDelete();
		obs_output_signal_stop(output, OBS_OUTPUT_ERROR);
		return;
	}

	stream_stop.Begin();
	obs_output_begin_data_capture(output, 0);
	running = true;
}

void WHIPOutput::SendDelete()
{
	if (resource_url.empty()) {
		do_log(LOG_DEBUG, "No resource URL available, not sending DELETE");
		return;
	}

	struct curl_slist *headers = NULL;
	if (!bearer_token.empty()) {
		auto bearer_token_header = std::string("Authorization: Bearer ") + bearer_token;
		headers = curl_slist_append(headers, bearer_token_header.c_str());
	}

	// Add user-agent to our requests
	headers = curl_slist_append(headers, user_agent.c_str());

	char error_buffer[CURL_ERROR_SIZE] = {};

	CURL *c = curl_easy_init();
	curl_easy_setopt(c, CURLOPT_HTTPHEADER, headers);
	curl_easy_setopt(c, CURLOPT_URL, resource_url.c_str());
	curl_easy_setopt(c, CURLOPT_CUSTOMREQUEST, "DELETE");
	curl_easy_setopt(c, CURLOPT_TIMEOUT, 8L);
	curl_easy_setopt(c, CURLOPT_ERRORBUFFER, error_buffer);

	auto doCleanup = [&]() {
		curl_easy_cleanup(c);
		curl_slist_free_all(headers);
	};

	CURLcode res = curl_easy_perform(c);
	if (res != CURLE_OK) {
		do_log(LOG_WARNING, "DELETE request for resource URL failed: %s",
		       error_buffer[0] ? error_buffer : curl_easy_strerror(res));
		doCleanup();
		return;
	}

	long response_code;
	curl_easy_getinfo(c, CURLINFO_RESPONSE_CODE, &response_code);
	if (response_code != 200) {
		do_log(LOG_WARNING, "DELETE request for resource URL failed. HTTP Code: %ld", response_code);
		doCleanup();
		return;
	}

	do_log(LOG_DEBUG, "Successfully performed DELETE request for resource URL");
	resource_url.clear();
	doCleanup();
}

void WHIPOutput::StopThread(bool signal)
{
	send_queue.Stop(signal);

	std::shared_ptr<rtc::PeerConnection> local_pc;
	std::shared_ptr<rtc::Track> local_audio;
	std::shared_ptr<rtc::Track> local_video;
	std::shared_ptr<rtc::RtcpSrReporter> local_audio_sr;
	std::shared_ptr<rtc::RtcpSrReporter> local_video_sr;
	{
		std::lock_guard<std::mutex> tl(tracks_mutex);
		local_pc = std::move(peer_connection);
		local_audio = std::move(audio_track);
		local_video = std::move(video_track);
		local_audio_sr = std::move(audio_sr_reporter);
		local_video_sr = std::move(video_sr_reporter);
		audio_rtp_clock = {};
		videoLayerStates.clear();
	}

	if (local_pc != nullptr) {
		local_pc->close();
	}
	local_audio = nullptr;
	local_video = nullptr;
	local_audio_sr = nullptr;
	local_video_sr = nullptr;
	local_pc = nullptr;

	SendDelete();

	/*
	 * "signal" exists because we have to preserve the "running" state
	 * across reconnect attempts. If we don't emit a signal if
	 * something calls obs_output_stop() and it's reconnecting, you'll
	 * desync the UI, as the output will be "stopped" and not
	 * "reconnecting", but the "stop" signal will have never been
	 * emitted.
	 */
	if (running && signal) {
		obs_output_signal_stop(output, OBS_OUTPUT_SUCCESS);
		running = false;
	}

	total_bytes_sent = 0;
	dropped_frames = 0;
	dropped_log_count = 0;
	connect_time_ms = 0;
	start_time_ns = 0;
}

WHIPSendOutcome WHIPOutput::Send(const void *data, size_t size, uint32_t timestamp,
				 const std::shared_ptr<rtc::Track> &track,
				 const std::shared_ptr<rtc::RtcpSrReporter> &rtcp_sr_reporter)
{
	if (track == nullptr || !track->isOpen()) {
		return WHIPSendOutcome::Skipped();
	}

	auto rtp_config = rtcp_sr_reporter->rtpConfig;

	rtp_config->timestamp = timestamp;

#if RTC_VERSION_MAJOR == 0 && RTC_VERSION_MINOR < 23
	// Get elapsed time in clock rate from last RTCP sender report
	auto report_elapsed_timestamp = rtp_config->timestamp - rtcp_sr_reporter->lastReportedTimestamp();

	// Check if last report was at least 1 second ago
	if (rtp_config->timestampToSeconds(report_elapsed_timestamp) > 1) {
		rtcp_sr_reporter->setNeedsToReport();
	}
#endif

	try {
		/* Avoid per-packet std::vector<rtc::byte> heap allocation + copy (#6574). */
		track->send(reinterpret_cast<const rtc::byte *>(data), size);
		total_bytes_sent += size;
		return WHIPSendOutcome::Sent();
	} catch (const std::exception &e) {
		return WHIPSendOutcome::Error(e.what());
	}
}

void register_whip_output()
{
	const uint32_t base_flags = OBS_OUTPUT_ENCODED | OBS_OUTPUT_SERVICE | OBS_OUTPUT_MULTI_TRACK_AV;

	const char *audio_codecs = "opus";
#ifdef ENABLE_HEVC
	const char *video_codecs = "h264;hevc;av1";
#else
	const char *video_codecs = "h264;av1";
#endif

	struct obs_output_info info = {};
	info.id = "whip_output";
	info.flags = OBS_OUTPUT_AV | base_flags;
	info.get_name = [](void *) -> const char * {
		return obs_module_text("Output.Name");
	};
	info.create = [](obs_data_t *settings, obs_output_t *output) -> void * {
		return new WHIPOutput(settings, output);
	};
	info.destroy = [](void *priv_data) {
		delete static_cast<WHIPOutput *>(priv_data);
	};
	info.start = [](void *priv_data) -> bool {
		return static_cast<WHIPOutput *>(priv_data)->Start();
	};
	info.stop = [](void *priv_data, uint64_t ts) {
		static_cast<WHIPOutput *>(priv_data)->StopAt(ts);
	};
	info.encoded_packet = [](void *priv_data, struct encoder_packet *packet) {
		static_cast<WHIPOutput *>(priv_data)->Data(packet);
	};
	info.get_defaults = [](obs_data_t *) {
	};
	info.get_properties = [](void *) -> obs_properties_t * {
		return obs_properties_create();
	};
	info.get_total_bytes = [](void *priv_data) -> uint64_t {
		return (uint64_t)static_cast<WHIPOutput *>(priv_data)->GetTotalBytes();
	};
	info.get_dropped_frames = [](void *priv_data) -> int {
		return static_cast<WHIPOutput *>(priv_data)->GetDroppedFrames();
	};
	info.get_connect_time_ms = [](void *priv_data) -> int {
		return static_cast<WHIPOutput *>(priv_data)->GetConnectTime();
	};
	info.encoded_video_codecs = video_codecs;
	info.encoded_audio_codecs = audio_codecs;
	info.protocols = "WHIP";

	obs_register_output(&info);

	info.id = "whip_output_video";
	info.flags = OBS_OUTPUT_VIDEO | base_flags;
	info.encoded_audio_codecs = nullptr;
	obs_register_output(&info);

	info.id = "whip_output_audio";
	info.flags = OBS_OUTPUT_AUDIO | base_flags;
	info.encoded_video_codecs = nullptr;
	info.encoded_audio_codecs = audio_codecs;
	obs_register_output(&info);
}
