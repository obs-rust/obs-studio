#pragma once

#include <obs.h>

#include <cstdint>

enum class WHIPStopAction {
	Send, /* send the packet */
	Skip, /* drop it, and go on */
	End,  /* drop it, and end the stream: returned once */
};

/* Stub: a stop ends the stream at once, as WHIPOutput does it. */
class WHIPStop {
public:
	void Begin() { live_ = true; }
	bool Request(uint64_t) { return false; }
	bool Cancel()
	{
		live_ = false;
		return false;
	}
	WHIPStopAction Packet(const struct encoder_packet &)
	{
		return live_ ? WHIPStopAction::Send : WHIPStopAction::Skip;
	}

private:
	bool live_ = false;
};
