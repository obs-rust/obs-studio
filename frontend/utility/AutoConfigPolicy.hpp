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

enum class OutputMode { Unset, Simple, Advanced };

struct SavePlan {
	bool writeSimpleMode;
	bool stream;
	bool recordingEncoder;
	bool fps;
};

constexpr bool changesOutputMode(OutputMode mode, bool switchToSimple)
{
	return mode == OutputMode::Unset || (mode == OutputMode::Advanced && switchToSimple);
}

constexpr SavePlan savePlan(Type type, OutputMode mode, bool switchToSimple, bool separateRecordingEncoder,
			    bool replaceFps)
{
	const bool writeSimpleMode = mode != OutputMode::Advanced || switchToSimple;
	return {writeSimpleMode, type == Type::Streaming, separateRecordingEncoder, replaceFps};
}

template<typename WriteMode> void applyOutputMode(SavePlan plan, WriteMode writeMode)
{
	if (plan.writeSimpleMode) {
		writeMode("Simple");
	}
}

} // namespace AutoConfigPolicy
