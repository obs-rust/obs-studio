#pragma once

#include <obs.h>

#include <cstddef>
#include <cstdint>
#include <exception>
#include <functional>
#include <mutex>
#include <string>
#include <utility>

static constexpr size_t WHIP_SEND_QUEUE_DEFAULT_MAX_PACKETS = 512;
static constexpr size_t WHIP_SEND_QUEUE_DEFAULT_MAX_BYTES = 32u * 1024u * 1024u;

enum class WHIPSendEnqueueResult {
	Enqueued,
	DroppedFull,
	Stopped,
	Failed,
};

enum class WHIPSendStatus {
	Sent,
	Skipped,
	Error,
	FatalError,
};

struct WHIPSendOutcome {
	WHIPSendStatus status = WHIPSendStatus::Sent;
	std::string error;

	static WHIPSendOutcome Sent() { return {WHIPSendStatus::Sent, {}}; }
	static WHIPSendOutcome Skipped() { return {WHIPSendStatus::Skipped, {}}; }
	static WHIPSendOutcome Error(std::string message) { return {WHIPSendStatus::Error, std::move(message)}; }
	static WHIPSendOutcome Fatal(std::string message) { return {WHIPSendStatus::FatalError, std::move(message)}; }
};

struct WHIPSendQueueStats {
	size_t sent_packets = 0;
	size_t sent_bytes = 0;
	size_t skipped_packets = 0;
	size_t dropped_packets = 0;
	size_t dropped_bytes = 0;
	size_t dropped_video_packets = 0;
	size_t send_errors = 0;
	size_t queued_packets = 0;
	size_t queued_bytes = 0;
	size_t peak_packets = 0;
	size_t peak_bytes = 0;
	bool failed = false;
	std::string last_error;
};

/*
 * RED baseline: mirrors WHIPOutput::Data() -> WHIPOutput::Send() executing
 * synchronously on the encoder/output callback thread with no async worker.
 */
template<typename Meta> class WHIPSendQueue {
public:
	using SendFn = std::function<WHIPSendOutcome(const struct encoder_packet &, Meta &)>;
	using ErrorFn = std::function<void(const std::string &, bool fatal)>;

	explicit WHIPSendQueue(size_t max_packets = WHIP_SEND_QUEUE_DEFAULT_MAX_PACKETS,
			       size_t max_bytes = WHIP_SEND_QUEUE_DEFAULT_MAX_BYTES)
		: max_packets_(max_packets), max_bytes_(max_bytes)
	{
	}

	~WHIPSendQueue() { Stop(false); }

	WHIPSendQueue(const WHIPSendQueue &) = delete;
	WHIPSendQueue &operator=(const WHIPSendQueue &) = delete;

	bool Start(SendFn send_fn, ErrorFn error_fn = {})
	{
		if (max_packets_ == 0 || !send_fn) {
			return false;
		}
		std::lock_guard<std::mutex> lock(mutex_);
		send_fn_ = std::move(send_fn);
		error_fn_ = std::move(error_fn);
		stats_ = WHIPSendQueueStats{};
		running_ = true;
		return true;
	}

	WHIPSendEnqueueResult Enqueue(struct encoder_packet *packet, Meta meta)
	{
		if (!packet) {
			return WHIPSendEnqueueResult::Stopped;
		}
		SendFn fn;
		ErrorFn err_fn;
		{
			std::lock_guard<std::mutex> lock(mutex_);
			if (!running_) {
				return WHIPSendEnqueueResult::Stopped;
			}
			if (stats_.failed) {
				return WHIPSendEnqueueResult::Failed;
			}
			fn = send_fn_;
			err_fn = error_fn_;
		}

		struct encoder_packet ref_pkt = {};
		obs_encoder_packet_ref(&ref_pkt, packet);

		WHIPSendOutcome outcome;
		try {
			outcome = fn(ref_pkt, meta);
		} catch (const std::exception &e) {
			outcome = WHIPSendOutcome::Error(e.what());
		} catch (...) {
			outcome = WHIPSendOutcome::Error("unknown send exception");
		}
		const size_t pkt_size = ref_pkt.size;
		obs_encoder_packet_release(&ref_pkt);

		bool notify_err = false;
		bool fatal = false;
		{
			std::lock_guard<std::mutex> lock(mutex_);
			switch (outcome.status) {
			case WHIPSendStatus::Sent:
				stats_.sent_packets++;
				stats_.sent_bytes += pkt_size;
				break;
			case WHIPSendStatus::Skipped:
				stats_.skipped_packets++;
				break;
			case WHIPSendStatus::Error:
				stats_.send_errors++;
				stats_.last_error = outcome.error;
				notify_err = true;
				break;
			case WHIPSendStatus::FatalError:
				stats_.send_errors++;
				stats_.last_error = outcome.error;
				stats_.failed = true;
				notify_err = true;
				fatal = true;
				break;
			}
		}
		if (notify_err && err_fn) {
			err_fn(outcome.error, fatal);
		}
		return WHIPSendEnqueueResult::Enqueued;
	}

	void Stop(bool drain = true)
	{
		(void)drain;
		std::lock_guard<std::mutex> lock(mutex_);
		running_ = false;
		send_fn_ = {};
		error_fn_ = {};
	}

	WHIPSendQueueStats Stats() const
	{
		std::lock_guard<std::mutex> lock(mutex_);
		return stats_;
	}

private:
	size_t max_packets_;
	size_t max_bytes_;
	mutable std::mutex mutex_;
	SendFn send_fn_;
	ErrorFn error_fn_;
	WHIPSendQueueStats stats_;
	bool running_ = false;
};
