#pragma once

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <string>

enum class CanvasOrientation : int {
	Landscape = 0,
	Portrait = 1,
	Square = 2,
};

enum class PortraitFitMode : int {
	Fill = 0,
	Fit = 1,
};

enum class CompanionRecordTrigger : uint32_t {
	None = 0,
	Manual = 1u << 0,
	LinkedMainStream = 1u << 1,
	LinkedMainRecord = 1u << 2,
};

enum class ConflictingVerticalPlugin : int {
	None = 0,
	AitumVertical = 1,
	AitumStreamSuite = 2,
};

inline const char *ConflictingVerticalPluginDisplayName(ConflictingVerticalPlugin plugin) noexcept
{
	switch (plugin) {
	case ConflictingVerticalPlugin::AitumVertical:
		return "Aitum Vertical";
	case ConflictingVerticalPlugin::AitumStreamSuite:
		return "Aitum Stream Suite";
	case ConflictingVerticalPlugin::None:
	default:
		return "";
	}
}

inline std::string AsciiLowerCopy(const char *raw)
{
	if (!raw || !*raw) {
		return {};
	}
	std::string out(raw);
	for (char &ch : out) {
		if (ch >= 'A' && ch <= 'Z') {
			ch = static_cast<char>(ch - 'A' + 'a');
		}
	}
	return out;
}

inline std::string ModuleFileStemLower(const char *pathOrFile)
{
	std::string s = AsciiLowerCopy(pathOrFile);
	if (s.empty()) {
		return {};
	}
	const std::size_t slash = s.find_last_of("/\\");
	if (slash != std::string::npos) {
		s.erase(0, slash + 1);
	}
	auto stripSuffix = [&s](const char *suffix, std::size_t len) {
		if (s.size() > len && s.compare(s.size() - len, len, suffix) == 0) {
			s.resize(s.size() - len);
		}
	};
	stripSuffix(".plugin", 7);
	stripSuffix(".dll", 4);
	stripSuffix(".so", 3);
	return s;
}

inline ConflictingVerticalPlugin DetectConflictingVerticalPluginMatch(const char *modName, const char *fileName,
								      const char *moduleId)
{
	const std::string lowerMod = AsciiLowerCopy(modName);
	const std::string stem = ModuleFileStemLower(fileName);
	const std::string lowerId = AsciiLowerCopy(moduleId);

	if (lowerMod == "vertical-canvas" || stem == "vertical-canvas" ||
	    lowerId == "a532a044-39bd-438f-885a-960bfdfc5475") {
		return ConflictingVerticalPlugin::AitumVertical;
	}
	if (lowerMod == "aitum-stream-suite" || stem == "aitum-stream-suite") {
		return ConflictingVerticalPlugin::AitumStreamSuite;
	}
	return ConflictingVerticalPlugin::None;
}

struct PortraitCanvasConfig {
	bool enabled = false;
	bool recordWithMainRecord = true;
	bool recordWithMainStream = false;
	PortraitFitMode fitMode = PortraitFitMode::Fill;
	uint32_t baseWidth = 0;
	uint32_t baseHeight = 0;
};

struct CompanionRecordState {
	bool active = false;
	bool manual = false;
	bool linkedByMainStream = false;
	bool linkedByMainRecord = false;

	bool IsLinked() const noexcept { return active && !manual && (linkedByMainStream || linkedByMainRecord); }

	bool OnManualStart(const PortraitCanvasConfig &cfg) noexcept
	{
		if (!cfg.enabled || active) {
			return false;
		}
		manual = true;
		return true;
	}

	bool OnMainStreamStart(const PortraitCanvasConfig &cfg) noexcept
	{
		if (!cfg.enabled || !cfg.recordWithMainStream) {
			return false;
		}
		linkedByMainStream = true;
		return !active;
	}

	bool OnMainStreamStop() noexcept
	{
		if (!linkedByMainStream) {
			return false;
		}
		linkedByMainStream = false;
		return active && !manual && !linkedByMainRecord;
	}

	bool OnMainRecordStart(const PortraitCanvasConfig &cfg) noexcept
	{
		if (!cfg.enabled || !cfg.recordWithMainRecord) {
			return false;
		}
		linkedByMainRecord = true;
		return !active;
	}

	bool OnMainRecordStop() noexcept
	{
		if (!linkedByMainRecord) {
			return false;
		}
		linkedByMainRecord = false;
		return active && !manual && !linkedByMainStream;
	}

	void MarkStarted() noexcept { active = true; }

	void MarkStartFailed(CompanionRecordTrigger failedTrigger) noexcept
	{
		switch (failedTrigger) {
		case CompanionRecordTrigger::Manual:
			manual = false;
			break;
		case CompanionRecordTrigger::LinkedMainStream:
			linkedByMainStream = false;
			break;
		case CompanionRecordTrigger::LinkedMainRecord:
			linkedByMainRecord = false;
			break;
		case CompanionRecordTrigger::None:
			break;
		}
		if (!active) {
			manual = false;
			linkedByMainStream = false;
			linkedByMainRecord = false;
		}
	}

	void Reset() noexcept
	{
		active = false;
		manual = false;
		linkedByMainStream = false;
		linkedByMainRecord = false;
	}
};

inline bool MigratePortraitRecordWithMainRecord(bool hasNewKey, bool newValue, bool hasLegacyKey,
						bool legacyValue) noexcept
{
	if (hasNewKey) {
		return newValue;
	}
	if (hasLegacyKey) {
		return legacyValue;
	}
	return true;
}

inline bool IsCompanionCanvasEffectivelyEnabled(const PortraitCanvasConfig &cfg, bool deferredByPlugin) noexcept
{
	return cfg.enabled && !deferredByPlugin;
}

inline PortraitCanvasConfig EffectivePortraitCanvasConfig(const PortraitCanvasConfig &cfg,
							  bool deferredByPlugin) noexcept
{
	PortraitCanvasConfig effective = cfg;
	if (deferredByPlugin) {
		effective.enabled = false;
	}
	return effective;
}

struct CompanionCanvasDimensions {
	uint32_t baseWidth = 1080;
	uint32_t baseHeight = 1920;
	uint32_t outputWidth = 1080;
	uint32_t outputHeight = 1920;
	CanvasOrientation orientation = CanvasOrientation::Portrait;
};

struct CompanionBoundsLayout {
	bool scaleOuter = true;
	float boundsX = 0.0f;
	float boundsY = 0.0f;
};

inline uint32_t AlignEvenCanvasDim(uint32_t value)
{
	if (value < 16) {
		return 16;
	}
	return value & ~1u;
}

inline CanvasOrientation DetectCanvasOrientation(uint32_t width, uint32_t height)
{
	if (width > height) {
		return CanvasOrientation::Landscape;
	}
	if (height > width) {
		return CanvasOrientation::Portrait;
	}
	return CanvasOrientation::Square;
}

inline CompanionCanvasDimensions CompanionDimensionsFromMain(uint32_t mainBaseW, uint32_t mainBaseH, uint32_t mainOutW,
							     uint32_t mainOutH, const PortraitCanvasConfig &cfg)
{
	CompanionCanvasDimensions result;
	if (cfg.baseWidth > 0 && cfg.baseHeight > 0) {
		uint32_t w = AlignEvenCanvasDim(cfg.baseWidth);
		uint32_t h = AlignEvenCanvasDim(cfg.baseHeight);
		result.baseWidth = w;
		result.baseHeight = h;
		result.outputWidth = w;
		result.outputHeight = h;
		result.orientation = DetectCanvasOrientation(w, h);
		return result;
	}

	CanvasOrientation mainOrient = DetectCanvasOrientation(mainBaseW, mainBaseH);
	if (mainOrient == CanvasOrientation::Landscape) {
		result.orientation = CanvasOrientation::Portrait;
		result.baseWidth = AlignEvenCanvasDim(mainBaseH);
		result.baseHeight = AlignEvenCanvasDim(mainBaseW);
		if (mainOutW > mainOutH && mainOutH >= 16) {
			result.outputWidth = AlignEvenCanvasDim(mainOutH);
			result.outputHeight = AlignEvenCanvasDim(mainOutW);
		} else {
			result.outputWidth = result.baseWidth;
			result.outputHeight = result.baseHeight;
		}
	} else if (mainOrient == CanvasOrientation::Portrait) {
		result.orientation = CanvasOrientation::Landscape;
		result.baseWidth = AlignEvenCanvasDim(mainBaseH);
		result.baseHeight = AlignEvenCanvasDim(mainBaseW);
		if (mainOutH > mainOutW && mainOutW >= 16) {
			result.outputWidth = AlignEvenCanvasDim(mainOutH);
			result.outputHeight = AlignEvenCanvasDim(mainOutW);
		} else {
			result.outputWidth = result.baseWidth;
			result.outputHeight = result.baseHeight;
		}
	} else {
		/* Square main canvas defaults to a 9:16 mobile portrait companion. */
		result.orientation = CanvasOrientation::Portrait;
		uint32_t w = AlignEvenCanvasDim(mainBaseW >= 16 ? mainBaseW : 1080u);
		uint32_t h = AlignEvenCanvasDim(static_cast<uint32_t>((static_cast<uint64_t>(w) * 16u) / 9u));
		result.baseWidth = w;
		result.baseHeight = h;
		result.outputWidth = w;
		result.outputHeight = h;
	}
	return result;
}

inline const char *CompanionCanvasName(CanvasOrientation companionOrientation)
{
	return companionOrientation == CanvasOrientation::Landscape ? "Landscape" : "Portrait";
}

inline std::string CompanionRecordingPath(const std::string &mainPath, CanvasOrientation companionOrientation)
{
	if (mainPath.empty()) {
		return {};
	}
	const std::string suffix = companionOrientation == CanvasOrientation::Landscape ? "_landscape" : "_portrait";
	const std::size_t slash = mainPath.find_last_of("/\\");
	const std::size_t dot = mainPath.find_last_of('.');
	if (dot != std::string::npos && (slash == std::string::npos || dot > slash)) {
		return mainPath.substr(0, dot) + suffix + mainPath.substr(dot);
	}
	return mainPath + suffix;
}

inline std::string CompanionStandaloneRecordingPath(const std::string &directory, const std::string &baseFilename,
						    const std::string &extension,
						    CanvasOrientation companionOrientation)
{
	if (directory.empty() || baseFilename.empty()) {
		return {};
	}
	const char sep = (directory.find('\\') != std::string::npos && directory.find('/') == std::string::npos) ? '\\'
														 : '/';
	std::string joined = directory;
	if (joined.back() != '/' && joined.back() != '\\') {
		joined.push_back(sep);
	}
	joined += baseFilename;
	if (!extension.empty()) {
		if (extension.front() != '.') {
			joined.push_back('.');
		}
		joined += extension;
	}
	return CompanionRecordingPath(joined, companionOrientation);
}

inline std::string FormatCompanionRecordTime(int totalSeconds, bool paused, bool linked)
{
	const int clamped = totalSeconds < 0 ? 0 : totalSeconds;
	const int sec = clamped % 60;
	const int totalMin = clamped / 60;
	const int min = totalMin % 60;
	const int hr = totalMin / 60;

	char buf[32];
	std::snprintf(buf, sizeof(buf), "%02d:%02d:%02d", hr, min, sec);
	std::string out(buf);
	if (paused && linked) {
		out += " (PAUSED, Linked)";
	} else if (paused) {
		out += " (PAUSED)";
	} else if (linked) {
		out += " (Linked)";
	}
	return out;
}

inline CompanionBoundsLayout CompanionItemBounds(uint32_t companionW, uint32_t companionH, PortraitFitMode fitMode)
{
	CompanionBoundsLayout layout;
	layout.scaleOuter = (fitMode == PortraitFitMode::Fill);
	layout.boundsX = static_cast<float>(companionW);
	layout.boundsY = static_cast<float>(companionH);
	return layout;
}

inline PortraitFitMode PortraitFitModeFromSaved(int raw)
{
	if (raw == static_cast<int>(PortraitFitMode::Fit)) {
		return PortraitFitMode::Fit;
	}
	return PortraitFitMode::Fill;
}
