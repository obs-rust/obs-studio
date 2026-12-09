#pragma once

#include <algorithm>
#include <cstdint>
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

struct PortraitCanvasConfig {
	bool enabled = false;
	bool simultaneousRecording = true;
	PortraitFitMode fitMode = PortraitFitMode::Fill;
	uint32_t baseWidth = 0;
	uint32_t baseHeight = 0;
};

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
