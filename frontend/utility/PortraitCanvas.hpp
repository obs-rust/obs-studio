#pragma once

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <functional>
#include <map>
#include <string>
#include <unordered_set>
#include <vector>

enum class CanvasOrientation : int {
	Landscape = 0,
	Portrait = 1,
	Square = 2,
};

enum class PortraitFitMode : int {
	Fill = 0,
	Fit = 1,
};

enum class CompanionCompositionMode : int {
	Mirror = 0,
	IndependentScenes = 1,
};

inline CompanionCompositionMode CompanionCompositionModeFromSaved(int raw) noexcept
{
	if (raw == static_cast<int>(CompanionCompositionMode::IndependentScenes)) {
		return CompanionCompositionMode::IndependentScenes;
	}
	return CompanionCompositionMode::Mirror;
}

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
	bool streamWithMainStream = false;
	PortraitFitMode fitMode = PortraitFitMode::Fill;
	CompanionCompositionMode compositionMode = CompanionCompositionMode::Mirror;
	bool linkScenesToMain = false;
	uint32_t baseWidth = 0;
	uint32_t baseHeight = 0;

	/* Vertical recording overrides (empty / 0 = inherit Main output). */
	std::string recEncoderId;
	uint32_t recBitrateKbps = 0;
	std::string recFormat;
	std::string recPath;

	/* Independent vertical streaming settings. */
	std::string streamServerUrl;
	std::string streamKey;
	std::string streamEncoderId;
	uint32_t streamBitrateKbps = 6000;
	uint32_t streamAudioTrack = 1;
};

struct CompanionStreamState {
	bool active = false;
	bool manual = false;
	bool linkedByMainStream = false;

	bool IsLinked() const noexcept { return active && !manual && linkedByMainStream; }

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
		if (!cfg.enabled || !cfg.streamWithMainStream) {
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
		return active && !manual;
	}

	void MarkStarted() noexcept { active = true; }

	void MarkStartFailed(bool wasManual) noexcept
	{
		if (wasManual) {
			manual = false;
		} else {
			linkedByMainStream = false;
		}
		if (!active) {
			manual = false;
			linkedByMainStream = false;
		}
	}

	void Reset() noexcept
	{
		active = false;
		manual = false;
		linkedByMainStream = false;
	}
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

inline std::string FormatCompanionStreamTime(int totalSeconds, bool linked)
{
	const int clamped = totalSeconds < 0 ? 0 : totalSeconds;
	const int sec = clamped % 60;
	const int totalMin = clamped / 60;
	const int min = totalMin % 60;
	const int hr = totalMin / 60;

	char buf[32];
	std::snprintf(buf, sizeof(buf), "%02d:%02d:%02d", hr, min, sec);
	std::string out(buf);
	if (linked) {
		out += " (Linked)";
	}
	return out;
}

inline bool IsValidCompanionStreamUrl(const std::string &url)
{
	std::size_t start = 0;
	while (start < url.size() &&
	       (url[start] == ' ' || url[start] == '\t' || url[start] == '\r' || url[start] == '\n')) {
		++start;
	}
	std::size_t end = url.size();
	while (end > start &&
	       (url[end - 1] == ' ' || url[end - 1] == '\t' || url[end - 1] == '\r' || url[end - 1] == '\n')) {
		--end;
	}
	const std::string trimmed = url.substr(start, end - start);
	if (trimmed.empty()) {
		return false;
	}
	std::string lower = AsciiLowerCopy(trimmed.c_str());
	std::size_t prefixLen = 0;
	if (lower.compare(0, 7, "rtmp://") == 0) {
		prefixLen = 7;
	} else if (lower.compare(0, 8, "rtmps://") == 0) {
		prefixLen = 8;
	} else {
		return false;
	}
	if (trimmed.size() <= prefixLen) {
		return false;
	}
	return trimmed[prefixLen] != '/' && trimmed[prefixLen] != ' ';
}

inline std::string ResolveCompanionEncoderId(const std::string &overrideId, const char *inheritedMainId)
{
	if (!overrideId.empty()) {
		return overrideId;
	}
	if (inheritedMainId && *inheritedMainId) {
		return std::string(inheritedMainId);
	}
	return std::string("obs_x264");
}

inline uint32_t ClampCompanionBitrateKbps(uint32_t raw, uint32_t fallbackKbps) noexcept
{
	if (raw == 0) {
		return fallbackKbps;
	}
	if (raw < 500u) {
		return 500u;
	}
	if (raw > 50000u) {
		return 50000u;
	}
	return raw;
}

inline uint32_t ClampCompanionAudioTrack(uint32_t raw) noexcept
{
	if (raw < 1u) {
		return 1u;
	}
	if (raw > 6u) {
		return 6u;
	}
	return raw;
}

inline std::string ResolveCompanionOutputIdForFormat(const std::string &format)
{
	if (format == "hybrid_mp4") {
		return "mp4_output";
	}
	if (format == "hybrid_mov") {
		return "mov_output";
	}
	return "ffmpeg_muxer";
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

class CompanionSceneLinkMap {
public:
	void SetLink(const std::string &mainUuid, const std::string &verticalUuid)
	{
		if (mainUuid.empty()) {
			return;
		}
		if (verticalUuid.empty()) {
			mainToVertical.erase(mainUuid);
		} else {
			mainToVertical[mainUuid] = verticalUuid;
		}
	}

	void ClearMainLink(const std::string &mainUuid) { mainToVertical.erase(mainUuid); }

	std::string ResolveVerticalForMain(const std::string &mainUuid) const
	{
		const auto it = mainToVertical.find(mainUuid);
		return it != mainToVertical.end() ? it->second : std::string();
	}

	bool IsVerticalLinked(const std::string &verticalUuid) const
	{
		if (verticalUuid.empty()) {
			return false;
		}
		for (const auto &kv : mainToVertical) {
			if (kv.second == verticalUuid) {
				return true;
			}
		}
		return false;
	}

	std::vector<std::string> MainScenesLinkedTo(const std::string &verticalUuid) const
	{
		std::vector<std::string> out;
		if (verticalUuid.empty()) {
			return out;
		}
		for (const auto &kv : mainToVertical) {
			if (kv.second == verticalUuid) {
				out.push_back(kv.first);
			}
		}
		return out;
	}

	std::size_t RemoveMainScene(const std::string &mainUuid) { return mainToVertical.erase(mainUuid); }

	std::size_t RemoveVerticalScene(const std::string &verticalUuid)
	{
		std::size_t removed = 0;
		for (auto it = mainToVertical.begin(); it != mainToVertical.end();) {
			if (it->second == verticalUuid) {
				it = mainToVertical.erase(it);
				++removed;
			} else {
				++it;
			}
		}
		return removed;
	}

	std::size_t PruneMissing(const std::unordered_set<std::string> &validMainUuids,
				 const std::unordered_set<std::string> &validVerticalUuids)
	{
		std::size_t removed = 0;
		for (auto it = mainToVertical.begin(); it != mainToVertical.end();) {
			if (validMainUuids.find(it->first) == validMainUuids.end() ||
			    validVerticalUuids.find(it->second) == validVerticalUuids.end()) {
				it = mainToVertical.erase(it);
				++removed;
			} else {
				++it;
			}
		}
		return removed;
	}

	void Clear() { mainToVertical.clear(); }
	bool Empty() const noexcept { return mainToVertical.empty(); }
	std::size_t Size() const noexcept { return mainToVertical.size(); }
	const std::map<std::string, std::string> &Entries() const noexcept { return mainToVertical; }

private:
	std::map<std::string, std::string> mainToVertical;
};

inline std::string ResolveLinkedVerticalSceneOnMainSwitch(const PortraitCanvasConfig &cfg,
							  const CompanionSceneLinkMap &links,
							  const std::string &newMainSceneUuid,
							  const std::string &currentVerticalSceneUuid)
{
	if (!cfg.enabled || cfg.compositionMode != CompanionCompositionMode::IndependentScenes ||
	    !cfg.linkScenesToMain || newMainSceneUuid.empty()) {
		return {};
	}
	std::string target = links.ResolveVerticalForMain(newMainSceneUuid);
	if (target.empty() || target == currentVerticalSceneUuid) {
		return {};
	}
	return target;
}

inline std::string UniqueCompanionSceneName(const std::string &baseName, const std::vector<std::string> &existingNames)
{
	std::string prefix = baseName.empty() ? std::string("Vertical Scene") : baseName;
	auto exists = [&existingNames](const std::string &candidate) {
		return std::find(existingNames.begin(), existingNames.end(), candidate) != existingNames.end();
	};
	if (!exists(prefix)) {
		return prefix;
	}
	for (std::size_t idx = 2; idx < 10000; ++idx) {
		std::string candidate = prefix + " " + std::to_string(idx);
		if (!exists(candidate)) {
			return candidate;
		}
	}
	return prefix;
}

inline std::vector<std::string> OrderCompanionSceneUuids(const std::vector<std::string> &savedOrder,
							 const std::vector<std::string> &liveUuids)
{
	std::unordered_set<std::string> liveSet(liveUuids.begin(), liveUuids.end());
	std::unordered_set<std::string> emitted;
	std::vector<std::string> ordered;
	ordered.reserve(liveUuids.size());

	for (const std::string &uuid : savedOrder) {
		if (liveSet.find(uuid) != liveSet.end() && emitted.insert(uuid).second) {
			ordered.push_back(uuid);
		}
	}
	for (const std::string &uuid : liveUuids) {
		if (emitted.insert(uuid).second) {
			ordered.push_back(uuid);
		}
	}
	return ordered;
}

struct CompanionPreviewViewport {
	int x = 0;
	int y = 0;
	float scale = 1.0f;
	uint32_t baseWidth = 0;
	uint32_t baseHeight = 0;
};

inline CompanionPreviewViewport ComputeCompanionPreviewViewport(uint32_t canvasW, uint32_t canvasH, uint32_t displayW,
								uint32_t displayH) noexcept
{
	CompanionPreviewViewport vp;
	vp.baseWidth = canvasW;
	vp.baseHeight = canvasH;
	if (canvasW == 0 || canvasH == 0 || displayW == 0 || displayH == 0) {
		vp.scale = 1.0f;
		return vp;
	}
	const double srcAspect = static_cast<double>(canvasW) / static_cast<double>(canvasH);
	const double dstAspect = static_cast<double>(displayW) / static_cast<double>(displayH);
	int newW = 0;
	int newH = 0;
	if (dstAspect > srcAspect) {
		const double exactScale = static_cast<double>(displayH) / static_cast<double>(canvasH);
		vp.scale = static_cast<float>(exactScale);
		newW = static_cast<int>(std::llround(static_cast<double>(canvasW) * exactScale));
		newH = static_cast<int>(displayH);
	} else {
		const double exactScale = static_cast<double>(displayW) / static_cast<double>(canvasW);
		vp.scale = static_cast<float>(exactScale);
		newW = static_cast<int>(displayW);
		newH = static_cast<int>(std::llround(static_cast<double>(canvasH) * exactScale));
	}
	vp.x = (static_cast<int>(displayW) - newW) / 2;
	vp.y = (static_cast<int>(displayH) - newH) / 2;
	return vp;
}

inline void CompanionScreenToCanvasPos(float qtX, float qtY, float pixelRatio, const CompanionPreviewViewport &vp,
				       float &outCanvasX, float &outCanvasY) noexcept
{
	const float safeRatio = pixelRatio > 0.0f ? pixelRatio : 1.0f;
	const float safeScale = vp.scale > 0.0f ? vp.scale : 1.0f;
	const float factor = safeRatio / safeScale;
	outCanvasX = (qtX - static_cast<float>(vp.x) / safeRatio) * factor;
	outCanvasY = (qtY - static_cast<float>(vp.y) / safeRatio) * factor;
}

inline void CompanionCanvasEdgeSnapOffset(float tlX, float tlY, float brX, float brY, uint32_t canvasW,
					  uint32_t canvasH, float snapDistCanvas, float &outDx, float &outDy) noexcept
{
	outDx = 0.0f;
	outDy = 0.0f;
	if (canvasW == 0 || canvasH == 0 || snapDistCanvas <= 0.0f) {
		return;
	}
	const float w = static_cast<float>(canvasW);
	const float h = static_cast<float>(canvasH);
	const float centerX = (tlX + brX) * 0.5f;
	const float centerY = (tlY + brY) * 0.5f;

	if (std::fabs(tlX) <= snapDistCanvas) {
		outDx = -tlX;
	} else if (std::fabs(w - brX) <= snapDistCanvas) {
		outDx = w - brX;
	} else if (std::fabs(w - (brX - tlX)) > snapDistCanvas && std::fabs(w * 0.5f - centerX) <= snapDistCanvas) {
		outDx = w * 0.5f - centerX;
	}

	if (std::fabs(tlY) <= snapDistCanvas) {
		outDy = -tlY;
	} else if (std::fabs(h - brY) <= snapDistCanvas) {
		outDy = h - brY;
	} else if (std::fabs(h - (brY - tlY)) > snapDistCanvas && std::fabs(h * 0.5f - centerY) <= snapDistCanvas) {
		outDy = h * 0.5f - centerY;
	}
}

inline bool ShouldEnableCompanionPreviewEditing(const PortraitCanvasConfig &cfg, bool deferredByPlugin) noexcept
{
	return IsCompanionCanvasEffectivelyEnabled(cfg, deferredByPlugin) &&
	       cfg.compositionMode == CompanionCompositionMode::IndependentScenes;
}

template<typename SceneT> class CanvasSceneProvider {
public:
	using Getter = std::function<SceneT()>;

	explicit CanvasSceneProvider(Getter defaultGetter) : defaultFn(std::move(defaultGetter)) {}

	void SetOverride(Getter overrideGetter) { overrideFn = std::move(overrideGetter); }
	void ClearOverride() { overrideFn = nullptr; }
	bool HasOverride() const noexcept { return static_cast<bool>(overrideFn); }

	SceneT Get() const
	{
		if (overrideFn) {
			return overrideFn();
		}
		return defaultFn ? defaultFn() : SceneT{};
	}

private:
	Getter defaultFn;
	Getter overrideFn;
};
