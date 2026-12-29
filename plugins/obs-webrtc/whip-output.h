#pragma once

#include <obs-module.h>
#include <util/curl/curl-helper.h>
#include <util/platform.h>
#include <util/base.h>
#include <util/dstr.h>

#include <string>
#include <atomic>
#include <limits>
#include <mutex>
#include <thread>
#include <algorithm>

#include <rtc/rtc.hpp>

#include "whip-rtp-timestamp.h"
#include "whip-send-queue.h"
#include "whip-stop.h"

struct videoLayerState {
	uint16_t sequenceNumber;
	struct whip_rtp_clock rtpClock;
	uint32_t ssrc;
	std::string rid;
};

struct WHIPPacketMeta {
	uint32_t timestamp = 0;
	bool is_video = false;
	std::shared_ptr<rtc::Track> track;
	std::shared_ptr<rtc::RtcpSrReporter> sr_reporter;
	std::shared_ptr<videoLayerState> layer_state;
};

class WHIPOutput {
public:
	WHIPOutput(obs_data_t *settings, obs_output_t *output);
	~WHIPOutput();

	bool Start();
	/* The stream goes on until the stop time; 0 ends it at once. */
	void StopAt(uint64_t ts);
	/* Ends the stream at once. Returns whether StopAt() had already asked
	 * for its end: then it is no error, and no reason to reconnect. */
	bool Stop(bool signal = true);
	void Data(struct encoder_packet *packet);

	inline size_t GetTotalBytes() { return total_bytes_sent; }

	inline int GetDroppedFrames()
	{
		const size_t dropped = dropped_frames.load(std::memory_order_relaxed);
		return static_cast<int>(
			std::min<size_t>(dropped, static_cast<size_t>(std::numeric_limits<int>::max())));
	}

	inline int GetConnectTime() { return connect_time_ms; }

private:
	void ConfigureAudioTrack(std::string media_stream_id, std::string cname);
	void ConfigureVideoTrack(std::string media_stream_id, std::string cname);
	bool Init();
	bool Setup();
	bool Connect();
	void StartThread();
	void SendDelete();
	void StopThread(bool signal);
	void ParseLinkHeader(std::string linkHeader, std::vector<rtc::IceServer> &iceServers);
	WHIPSendOutcome Send(const void *data, size_t size, uint32_t timestamp,
			     const std::shared_ptr<rtc::Track> &track,
			     const std::shared_ptr<rtc::RtcpSrReporter> &rtcp_sr_reporter);

	obs_output_t *output;

	std::string endpoint_url;
	std::string bearer_token;
	std::string resource_url;

	std::atomic<bool> running;

	std::mutex start_stop_mutex;
	std::thread start_stop_thread;

	std::mutex tracks_mutex;
	uint32_t base_ssrc;
	std::shared_ptr<rtc::PeerConnection> peer_connection;
	std::shared_ptr<rtc::Track> audio_track;
	std::shared_ptr<rtc::Track> video_track;
	std::shared_ptr<rtc::RtcpSrReporter> audio_sr_reporter;
	std::shared_ptr<rtc::RtcpSrReporter> video_sr_reporter;

	std::map<obs_encoder_t *, std::shared_ptr<videoLayerState>> videoLayerStates;

	WHIPSendQueue<WHIPPacketMeta> send_queue;
	WHIPStop stream_stop;

	std::atomic<size_t> total_bytes_sent;
	std::atomic<size_t> dropped_frames;
	std::atomic<size_t> dropped_log_count;
	std::atomic<int> connect_time_ms;
	int64_t start_time_ns;
	struct whip_rtp_clock audio_rtp_clock;
};

void register_whip_output();
