#pragma once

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
	uint32_t baseWidth = 0;
	uint32_t baseHeight = 0;
	uint32_t outputWidth = 0;
	uint32_t outputHeight = 0;
	CanvasOrientation orientation = CanvasOrientation::Portrait;
};

struct CompanionBoundsLayout {
	bool scaleOuter = true;
	float boundsX = 0.0f;
	float boundsY = 0.0f;
};

/* Stubs for RED commit (Refs #6368). */
inline CanvasOrientation DetectCanvasOrientation(uint32_t width, uint32_t height)
{
	(void)width;
	(void)height;
	return CanvasOrientation::Landscape;
}

inline CompanionCanvasDimensions CompanionDimensionsFromMain(uint32_t mainBaseW, uint32_t mainBaseH,
							     uint32_t mainOutW, uint32_t mainOutH,
							     const PortraitCanvasConfig &cfg)
{
	(void)mainBaseW;
	(void)mainBaseH;
	(void)mainOutW;
	(void)mainOutH;
	(void)cfg;
	return {};
}

inline const char *CompanionCanvasName(CanvasOrientation companionOrientation)
{
	(void)companionOrientation;
	return "";
}

inline std::string CompanionRecordingPath(const std::string &mainPath, CanvasOrientation companionOrientation)
{
	(void)companionOrientation;
	return mainPath;
}

inline CompanionBoundsLayout CompanionItemBounds(uint32_t companionW, uint32_t companionH, PortraitFitMode fitMode)
{
	(void)companionW;
	(void)companionH;
	(void)fitMode;
	return {};
}

inline PortraitFitMode PortraitFitModeFromSaved(int raw)
{
	(void)raw;
	return PortraitFitMode::Fill;
}
