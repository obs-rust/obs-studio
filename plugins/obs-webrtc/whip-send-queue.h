#pragma once

#include <obs.h>

#include <condition_variable>
#include <cstddef>
#include <cstdint>
#include <exception>
#include <functional>
#include <mutex>
#include <string>
#include <thread>
#include <utility>
#include <vector>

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
 * Bounded FIFO async send queue for WHIP output packets (#6574).
 *
 * Enqueue() runs on the OBS encoder/output callback thread without blocking on
 * transport send I/O: it checks packet and byte capacity (including the single
 * in-flight packet), takes a zero-copy reference via obs_encoder_packet_ref(),
 * stores the entry in a pre-allocated ring buffer, and wakes the single send
 * worker thread. The worker preserves strict FIFO ordering across all tracks
 * and simulcast layers, releases packet references outside the queue lock, and
 * propagates send errors without terminating the thread.
 */
template<typename Meta> class WHIPSendQueue {
public:
	using SendFn = std::function<WHIPSendOutcome(const struct encoder_packet &, Meta &)>;
	using ErrorFn = std::function<void(const std::string &, bool fatal)>;

	explicit WHIPSendQueue(size_t max_packets = WHIP_SEND_QUEUE_DEFAULT_MAX_PACKETS,
			       size_t max_bytes = WHIP_SEND_QUEUE_DEFAULT_MAX_BYTES)
		: max_packets_(max_packets),
		  max_bytes_(max_bytes)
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

		std::lock_guard<std::mutex> lifecycle_lock(lifecycle_mutex_);
		StopLocked(false);

		{
			std::lock_guard<std::mutex> lock(mutex_);
			ring_.assign(max_packets_, Entry{});
			head_ = 0;
			tail_ = 0;
			queued_packets_ = 0;
			queued_bytes_ = 0;
			in_flight_packets_ = 0;
			in_flight_bytes_ = 0;
			stopping_ = false;
			drain_on_stop_ = false;
			stats_ = WHIPSendQueueStats{};
			send_fn_ = std::move(send_fn);
			error_fn_ = std::move(error_fn);
			running_ = true;
		}

		try {
			worker_ = std::thread(&WHIPSendQueue::WorkerLoop, this);
		} catch (...) {
			std::lock_guard<std::mutex> lock(mutex_);
			running_ = false;
			send_fn_ = {};
			error_fn_ = {};
			ring_.clear();
			return false;
		}
		return true;
	}

	WHIPSendEnqueueResult Enqueue(struct encoder_packet *packet, Meta meta)
	{
		if (!packet) {
			return WHIPSendEnqueueResult::Stopped;
		}

		{
			std::lock_guard<std::mutex> lock(mutex_);
			if (!running_ || stopping_) {
				return WHIPSendEnqueueResult::Stopped;
			}
			if (stats_.failed) {
				return WHIPSendEnqueueResult::Failed;
			}

			const size_t outstanding_packets = queued_packets_ + in_flight_packets_;
			const size_t outstanding_bytes = queued_bytes_ + in_flight_bytes_;
			if (outstanding_packets >= max_packets_ || packet->size > max_bytes_ ||
			    outstanding_bytes > max_bytes_ - packet->size) {
				stats_.dropped_packets++;
				stats_.dropped_bytes += packet->size;
				if (packet->type == OBS_ENCODER_VIDEO) {
					stats_.dropped_video_packets++;
				}
				return WHIPSendEnqueueResult::DroppedFull;
			}

			Entry &slot = ring_[tail_];
			obs_encoder_packet_ref(&slot.packet, packet);
			slot.has_packet = true;
			slot.meta = std::move(meta);
			tail_ = (tail_ + 1) % max_packets_;
			queued_packets_++;
			queued_bytes_ += packet->size;
			stats_.queued_packets = queued_packets_;
			stats_.queued_bytes = queued_bytes_;

			const size_t new_outstanding_packets = queued_packets_ + in_flight_packets_;
			const size_t new_outstanding_bytes = queued_bytes_ + in_flight_bytes_;
			if (new_outstanding_packets > stats_.peak_packets) {
				stats_.peak_packets = new_outstanding_packets;
			}
			if (new_outstanding_bytes > stats_.peak_bytes) {
				stats_.peak_bytes = new_outstanding_bytes;
			}
		}

		cv_.notify_one();
		return WHIPSendEnqueueResult::Enqueued;
	}

	void Stop(bool drain = true)
	{
		std::lock_guard<std::mutex> lifecycle_lock(lifecycle_mutex_);
		StopLocked(drain);
	}

	WHIPSendQueueStats Stats() const
	{
		std::lock_guard<std::mutex> lock(mutex_);
		return stats_;
	}

private:
	struct Entry {
		struct encoder_packet packet = {};
		bool has_packet = false;
		Meta meta = {};
	};

	void TakeQueuedLocked(std::vector<Entry> &out)
	{
		while (queued_packets_ > 0) {
			out.push_back(std::move(ring_[head_]));
			ring_[head_] = Entry{};
			head_ = (head_ + 1) % max_packets_;
			queued_packets_--;
		}
		head_ = 0;
		tail_ = 0;
		queued_bytes_ = 0;
		stats_.queued_packets = 0;
		stats_.queued_bytes = 0;
	}

	static void ReleaseEntries(std::vector<Entry> &entries)
	{
		for (auto &entry : entries) {
			if (entry.has_packet) {
				obs_encoder_packet_release(&entry.packet);
				entry.has_packet = false;
			}
			entry.meta = Meta{};
		}
		entries.clear();
	}

	void StopLocked(bool drain)
	{
		std::vector<Entry> discarded;
		{
			std::lock_guard<std::mutex> lock(mutex_);
			if (!running_ && !worker_.joinable()) {
				return;
			}
			stopping_ = true;
			drain_on_stop_ = drain;
			if (!drain) {
				TakeQueuedLocked(discarded);
			}
		}

		cv_.notify_all();
		ReleaseEntries(discarded);

		if (worker_.joinable()) {
			worker_.join();
		}

		{
			std::lock_guard<std::mutex> lock(mutex_);
			TakeQueuedLocked(discarded);
			running_ = false;
			send_fn_ = {};
			error_fn_ = {};
			ring_.clear();
		}
		ReleaseEntries(discarded);
	}

	void WorkerLoop()
	{
		for (;;) {
			Entry item;
			size_t item_size = 0;
			SendFn send_cb;
			std::vector<Entry> discarded;

			{
				std::unique_lock<std::mutex> lock(mutex_);
				cv_.wait(lock, [this]() { return queued_packets_ > 0 || stopping_ || stats_.failed; });

				if (stats_.failed || (stopping_ && (!drain_on_stop_ || queued_packets_ == 0))) {
					TakeQueuedLocked(discarded);
					break;
				}

				item = std::move(ring_[head_]);
				ring_[head_] = Entry{};
				head_ = (head_ + 1) % max_packets_;
				item_size = item.packet.size;
				queued_packets_--;
				queued_bytes_ -= item_size;
				stats_.queued_packets = queued_packets_;
				stats_.queued_bytes = queued_bytes_;
				in_flight_packets_++;
				in_flight_bytes_ += item_size;
				send_cb = send_fn_;
			}

			WHIPSendOutcome outcome;
			try {
				outcome = send_cb(item.packet, item.meta);
			} catch (const std::exception &e) {
				outcome = WHIPSendOutcome::Error(e.what());
			} catch (...) {
				outcome = WHIPSendOutcome::Error("unknown send exception");
			}

			if (item.has_packet) {
				obs_encoder_packet_release(&item.packet);
				item.has_packet = false;
			}
			item.meta = Meta{};

			ErrorFn error_cb;
			std::string error_msg;
			bool fatal = false;

			{
				std::lock_guard<std::mutex> lock(mutex_);
				in_flight_packets_--;
				in_flight_bytes_ -= item_size;

				switch (outcome.status) {
				case WHIPSendStatus::Sent:
					stats_.sent_packets++;
					stats_.sent_bytes += item_size;
					break;
				case WHIPSendStatus::Skipped:
					stats_.skipped_packets++;
					break;
				case WHIPSendStatus::Error:
					stats_.send_errors++;
					stats_.last_error = outcome.error;
					error_cb = error_fn_;
					error_msg = outcome.error;
					fatal = false;
					break;
				case WHIPSendStatus::FatalError:
					stats_.send_errors++;
					stats_.last_error = outcome.error;
					stats_.failed = true;
					TakeQueuedLocked(discarded);
					error_cb = error_fn_;
					error_msg = outcome.error;
					fatal = true;
					break;
				}
			}

			ReleaseEntries(discarded);

			if (error_cb) {
				try {
					error_cb(error_msg, fatal);
				} catch (...) {
				}
			}
		}

		std::vector<Entry> trailing;
		{
			std::lock_guard<std::mutex> lock(mutex_);
			TakeQueuedLocked(trailing);
		}
		ReleaseEntries(trailing);
	}

	size_t max_packets_;
	size_t max_bytes_;
	std::mutex lifecycle_mutex_;
	mutable std::mutex mutex_;
	std::condition_variable cv_;
	std::thread worker_;
	std::vector<Entry> ring_;
	size_t head_ = 0;
	size_t tail_ = 0;
	size_t queued_packets_ = 0;
	size_t queued_bytes_ = 0;
	size_t in_flight_packets_ = 0;
	size_t in_flight_bytes_ = 0;
	SendFn send_fn_;
	ErrorFn error_fn_;
	WHIPSendQueueStats stats_;
	bool running_ = false;
	bool stopping_ = false;
	bool drain_on_stop_ = false;
};
