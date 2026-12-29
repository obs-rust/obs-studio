#pragma once

#include <obs.h>
#include "shared/output-stop/output-stop.h"

#include <cstdint>
#include <mutex>

enum class WHIPStopAction {
	Send, /* send the packet */
	Skip, /* drop it, and go on */
	End,  /* drop it, and end the stream: returned once */
};

/* When a WHIP stream ends (#8310). libobs stops an output with a stop time.
 * The packets before it belong to the stream, and the encoder gives out the
 * last of them later, so the first packet past the stop time ends it.
 *
 * The packets, the user and the connection call from different threads. */
class WHIPStop {
public:
	/* Before the first packet of each connection. */
	void Begin()
	{
		std::lock_guard<std::mutex> lock(mutex_);
		live_ = true;
		pending_ = false;
		output_stop_reset(&state_);
	}

	/* A stop with the stop time in nanoseconds. Returns false if no packet
	 * will end the stream, so that the caller has to: a forced stop (0), or
	 * there is no connection. */
	bool Request(uint64_t stop_ts)
	{
		std::lock_guard<std::mutex> lock(mutex_);
		if (!live_ || !stop_ts) {
			return false;
		}
		if (!pending_) {
			pending_ = true;
			stop_usec_ = static_cast<int64_t>(stop_ts / 1000);
		}
		return true;
	}

	/* The stream ends now. Returns whether a requested stop was pending. */
	bool Cancel()
	{
		std::lock_guard<std::mutex> lock(mutex_);
		const bool pending = pending_;
		live_ = false;
		pending_ = false;
		return pending;
	}

	WHIPStopAction Packet(const struct encoder_packet &packet)
	{
		std::lock_guard<std::mutex> lock(mutex_);
		if (!live_) {
			return WHIPStopAction::Skip;
		}
		if (pending_) {
			switch (output_stop_check(&state_, &packet, stop_usec_)) {
			case OUTPUT_STOP_WRITE:
				break;
			case OUTPUT_STOP_SKIP:
				return WHIPStopAction::Skip;
			case OUTPUT_STOP_END:
				live_ = false;
				pending_ = false;
				return WHIPStopAction::End;
			}
		}
		output_stop_written(&state_, &packet);
		return WHIPStopAction::Send;
	}

private:
	std::mutex mutex_;
	bool live_ = false;
	bool pending_ = false;
	int64_t stop_usec_ = 0;
	struct output_stop state_ = {};
};
