#pragma once

namespace AutoConfigPolicy {

struct Usage {
	bool stream = true;
	bool record = false;
	bool virtualCamera = false;

	constexpr bool complete() const { return stream || record || virtualCamera; }
};

enum Page { StartPage, VideoPage, StreamPage, TestPage };

struct Route {
	Page afterStart;
	Page afterVideo;
};

constexpr Route route(Usage usage)
{
	return {usage.virtualCamera ? TestPage : VideoPage, usage.stream ? StreamPage : TestPage};
}

enum class Stage { Starting, BandwidthTest, StreamEncoder, RecordingEncoder, Finished };

constexpr Stage nextStage(Stage stage, Usage usage, bool bandwidthTest)
{
	switch (stage) {
	case Stage::Starting:
		if (usage.stream) {
			return bandwidthTest ? Stage::BandwidthTest : Stage::StreamEncoder;
		}
		return usage.record ? Stage::RecordingEncoder : Stage::Finished;
	case Stage::BandwidthTest:
		return Stage::StreamEncoder;
	case Stage::StreamEncoder:
		return usage.record ? Stage::RecordingEncoder : Stage::Finished;
	case Stage::RecordingEncoder:
	case Stage::Finished:
		return Stage::Finished;
	}
	return Stage::Finished;
}

enum class Encoder { x264, NVENC, QSV, AMD, Apple, VAAPI, Stream };
enum class Quality { Stream, High };

struct Hardware {
	bool nvenc = false;
	bool qsv = false;
	bool apple = false;
	bool amd = false;
	bool vaapi = false;
};

constexpr Encoder preferredHardware(Hardware hardware, Encoder avoid = Encoder::x264)
{
	const struct {
		Encoder encoder;
		bool available;
	} candidates[] = {{Encoder::NVENC, hardware.nvenc},
			  {Encoder::QSV, hardware.qsv},
			  {Encoder::Apple, hardware.apple},
			  {Encoder::AMD, hardware.amd},
			  {Encoder::VAAPI, hardware.vaapi}};
	Encoder fallback = Encoder::x264;
	for (const auto &candidate : candidates) {
		if (candidate.available) {
			if (candidate.encoder != avoid) {
				return candidate.encoder;
			}
			fallback = candidate.encoder;
		}
	}
	return fallback;
}

constexpr Encoder streamEncoder(Hardware hardware, bool preferHardware, bool qsvNeedsFallback)
{
	// Keep the existing Simple streaming encoder choices. VAAPI is a recording option.
	hardware.vaapi = false;
	const auto preferred = preferredHardware(hardware);
	return preferHardware && !(preferred == Encoder::QSV && qsvNeedsFallback) ? preferred : Encoder::x264;
}

struct RecordingPlan {
	Encoder encoder = Encoder::Stream;
	Quality quality = Quality::Stream;
	bool probeFailed = false;
};

constexpr RecordingPlan recordingPlan(Usage usage, Hardware hardware, Encoder streaming, bool probeSucceeded = true)
{
	if (!usage.record) {
		return {};
	}
	if (!usage.stream) {
		return {preferredHardware(hardware), Quality::High};
	}
	const auto encoder = preferredHardware(hardware, streaming);
	if (encoder == Encoder::x264) {
		return {};
	}
	if (!probeSucceeded) {
		return {Encoder::Stream, Quality::Stream, true};
	}
	return {encoder, Quality::High};
}

enum class OutputMode { Unset, Simple, Advanced };

struct SavePlan {
	bool writeSimpleMode;
	bool stream;
	bool recordingEncoder;
	bool recordingQuality;
	bool fps;
};

constexpr bool changesOutputMode(OutputMode mode, bool switchToSimple)
{
	return mode == OutputMode::Unset || (mode == OutputMode::Advanced && switchToSimple);
}

constexpr SavePlan savePlan(Usage usage, OutputMode mode, bool switchToSimple, RecordingPlan recording, bool replaceFps)
{
	const bool writeSimpleMode = (usage.stream || usage.record) && (mode != OutputMode::Advanced || switchToSimple);
	return {writeSimpleMode, usage.stream, usage.record && recording.encoder != Encoder::Stream, usage.record,
		replaceFps || usage.virtualCamera};
}

template<typename WriteMode> void applyOutputMode(SavePlan plan, WriteMode writeMode)
{
	if (plan.writeSimpleMode) {
		writeMode("Simple");
	}
}

enum class LatencyScope { Profile, User };

template<typename Write> void applyLatency(SavePlan plan, bool lowLatency, Write write)
{
	if (!lowLatency || !plan.stream || !plan.writeSimpleMode) {
		return;
	}

	write(LatencyScope::Profile, "SimpleOutput", "StreamLowLatency",
	      "Basic.Settings.Output.Simple.StreamLowLatency", true);
	write(LatencyScope::Profile, "Output", "DelayEnable", "Basic.Settings.Advanced.StreamDelay", false);
	write(LatencyScope::User, "Audio", "LowLatencyAudioBuffering",
	      "Basic.AutoConfig.TestPage.Result.LowLatencyAudio", true);
}

} // namespace AutoConfigPolicy
