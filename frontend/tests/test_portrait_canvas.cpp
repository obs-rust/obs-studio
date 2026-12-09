#include "../utility/PortraitCanvas.hpp"

#include <cassert>
#include <string>

int main()
{
	// Orientation detection for landscape (desktop), portrait (mobile), and square.
	assert(DetectCanvasOrientation(1920, 1080) == CanvasOrientation::Landscape);
	assert(DetectCanvasOrientation(1080, 1920) == CanvasOrientation::Portrait);
	assert(DetectCanvasOrientation(1080, 1080) == CanvasOrientation::Square);

	// Landscape desktop main (1920x1080) -> Portrait mobile companion (1080x1920).
	PortraitCanvasConfig defaults;
	assert(!defaults.enabled);
	assert(defaults.simultaneousRecording);
	assert(defaults.fitMode == PortraitFitMode::Fill);

	CompanionCanvasDimensions portrait = CompanionDimensionsFromMain(1920, 1080, 1920, 1080, defaults);
	assert(portrait.orientation == CanvasOrientation::Portrait);
	assert(portrait.baseWidth == 1080);
	assert(portrait.baseHeight == 1920);
	assert(portrait.outputWidth == 1080);
	assert(portrait.outputHeight == 1920);
	assert(std::string(CompanionCanvasName(portrait.orientation)) == "Portrait");

	// Downscaled output (2560x1440 base, 1920x1080 output) swaps both cleanly.
	CompanionCanvasDimensions downscaled = CompanionDimensionsFromMain(2560, 1440, 1920, 1080, defaults);
	assert(downscaled.orientation == CanvasOrientation::Portrait);
	assert(downscaled.baseWidth == 1440);
	assert(downscaled.baseHeight == 2560);
	assert(downscaled.outputWidth == 1080);
	assert(downscaled.outputHeight == 1920);

	// Portrait mobile main (1080x1920) -> Landscape desktop companion (1920x1080).
	CompanionCanvasDimensions landscape = CompanionDimensionsFromMain(1080, 1920, 1080, 1920, defaults);
	assert(landscape.orientation == CanvasOrientation::Landscape);
	assert(landscape.baseWidth == 1920);
	assert(landscape.baseHeight == 1080);
	assert(landscape.outputWidth == 1920);
	assert(landscape.outputHeight == 1080);
	assert(std::string(CompanionCanvasName(landscape.orientation)) == "Landscape");

	// Square main (1080x1080) defaults to 9:16 portrait mobile companion (1080x1920).
	CompanionCanvasDimensions fromSquare = CompanionDimensionsFromMain(1080, 1080, 1080, 1080, defaults);
	assert(fromSquare.orientation == CanvasOrientation::Portrait);
	assert(fromSquare.baseWidth == 1080);
	assert(fromSquare.baseHeight == 1920);

	// Custom dimensions override and round odd sizes to even >= 16 for YUV codecs.
	PortraitCanvasConfig custom;
	custom.baseWidth = 721;
	custom.baseHeight = 1281;
	CompanionCanvasDimensions customDims = CompanionDimensionsFromMain(1920, 1080, 1920, 1080, custom);
	assert(customDims.orientation == CanvasOrientation::Portrait);
	assert(customDims.baseWidth == 720);
	assert(customDims.baseHeight == 1280);
	assert(customDims.outputWidth == 720);
	assert(customDims.outputHeight == 1280);

	// Companion recording paths: keep parent dirs with dots intact, insert suffix before ext.
	assert(CompanionRecordingPath("/home/user.name/Videos/2026-12-08.mkv", CanvasOrientation::Portrait) ==
	       "/home/user.name/Videos/2026-12-08_portrait.mkv");
	assert(CompanionRecordingPath("C:\\Users\\a.b\\Videos\\clip.mp4", CanvasOrientation::Landscape) ==
	       "C:\\Users\\a.b\\Videos\\clip_landscape.mp4");
	assert(CompanionRecordingPath("/home/user.name/Videos/noext", CanvasOrientation::Portrait) ==
	       "/home/user.name/Videos/noext_portrait");
	assert(CompanionRecordingPath("recording.mov", CanvasOrientation::Portrait) == "recording_portrait.mov");
	assert(CompanionRecordingPath("", CanvasOrientation::Portrait).empty());

	// Fill (center-crop) vs Fit (letterbox) bounds mapping.
	CompanionBoundsLayout fill = CompanionItemBounds(1080, 1920, PortraitFitMode::Fill);
	assert(fill.scaleOuter);
	assert(fill.boundsX == 1080.0f);
	assert(fill.boundsY == 1920.0f);

	CompanionBoundsLayout fit = CompanionItemBounds(1080, 1920, PortraitFitMode::Fit);
	assert(!fit.scaleOuter);
	assert(fit.boundsX == 1080.0f);
	assert(fit.boundsY == 1920.0f);

	// Saved fit mode clamping.
	assert(PortraitFitModeFromSaved(0) == PortraitFitMode::Fill);
	assert(PortraitFitModeFromSaved(1) == PortraitFitMode::Fit);
	assert(PortraitFitModeFromSaved(-1) == PortraitFitMode::Fill);
	assert(PortraitFitModeFromSaved(99) == PortraitFitMode::Fill);
	return 0;
}
