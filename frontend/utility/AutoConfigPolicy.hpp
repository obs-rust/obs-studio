#pragma once

namespace AutoConfigPolicy {

enum class Type { Streaming, Recording, VirtualCam };
enum Page { StartPage, VideoPage, StreamPage, TestPage };

struct Route {
	const char *description;
	Page afterStart;
	Page afterVideo;
};

constexpr Route route(Type type)
{
	switch (type) {
	case Type::Streaming:
		return {"Basic.AutoConfig.StartPage.Streaming.Description", VideoPage, StreamPage};
	case Type::Recording:
		return {"Basic.AutoConfig.StartPage.Recording.Description", VideoPage, TestPage};
	case Type::VirtualCam:
		return {"Basic.AutoConfig.StartPage.VirtualCam.Description", TestPage, TestPage};
	}
	return {};
}

template<typename WriteMode> void applyOutputMode(const char *, bool, WriteMode writeMode)
{
	writeMode("Simple");
}

} // namespace AutoConfigPolicy
