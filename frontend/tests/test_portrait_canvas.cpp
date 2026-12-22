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
	assert(defaults.recordWithMainRecord);
	assert(!defaults.recordWithMainStream);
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

	// Legacy SimultaneousRecording -> recordWithMainRecord migration (#7469).
	assert(MigratePortraitRecordWithMainRecord(false, false, false, false) == true);
	assert(MigratePortraitRecordWithMainRecord(false, true, true, false) == false);
	assert(MigratePortraitRecordWithMainRecord(false, false, true, true) == true);
	assert(MigratePortraitRecordWithMainRecord(true, false, true, true) == false);
	assert(MigratePortraitRecordWithMainRecord(true, true, true, false) == true);

	// Standalone vertical recording path builder when Main is not recording (#7469).
	assert(CompanionStandaloneRecordingPath("/home/user/Videos", "2026-12-21_21-00-00", "mkv",
						CanvasOrientation::Portrait) ==
	       "/home/user/Videos/2026-12-21_21-00-00_portrait.mkv");
	assert(CompanionStandaloneRecordingPath("/home/user/Videos/", "clip", ".mp4", CanvasOrientation::Portrait) ==
	       "/home/user/Videos/clip_portrait.mp4");
	assert(CompanionStandaloneRecordingPath("C:\\Users\\a\\Videos\\", "clip", "mov",
						CanvasOrientation::Landscape) ==
	       "C:\\Users\\a\\Videos\\clip_landscape.mov");
	assert(CompanionStandaloneRecordingPath("C:\\Users\\a\\Videos", "clip", "", CanvasOrientation::Portrait) ==
	       "C:\\Users\\a\\Videos\\clip_portrait");
	assert(CompanionStandaloneRecordingPath("", "clip", "mkv", CanvasOrientation::Portrait).empty());
	assert(CompanionStandaloneRecordingPath("/home/user/Videos", "", "mkv", CanvasOrientation::Portrait).empty());

	// Linked recording ownership state machine (#7469).
	{
		// Case 1: Record vertical when streaming main.
		PortraitCanvasConfig cfg;
		cfg.enabled = true;
		cfg.recordWithMainStream = true;
		cfg.recordWithMainRecord = false;
		CompanionRecordState state;

		assert(!state.IsLinked());
		assert(state.OnMainStreamStart(cfg));
		state.MarkStarted();
		assert(state.active);
		assert(state.IsLinked());
		// Main record disabled -> no-op.
		assert(!state.OnMainRecordStart(cfg));
		assert(!state.OnMainRecordStop());
		// Main stream stop stops linked vertical recording.
		assert(state.OnMainStreamStop());
		state.Reset();
		assert(!state.active);
		assert(!state.IsLinked());
	}
	{
		// Case 2: Overlapping stream + record links keep vertical alive until last link stops.
		PortraitCanvasConfig cfg;
		cfg.enabled = true;
		cfg.recordWithMainStream = true;
		cfg.recordWithMainRecord = true;
		CompanionRecordState state;

		assert(state.OnMainStreamStart(cfg));
		state.MarkStarted();
		// Main recording starts mid-stream -> already active, do not restart.
		assert(!state.OnMainRecordStart(cfg));
		assert(state.IsLinked());
		// Main recording stops while stream is still live -> keep vertical recording alive.
		assert(!state.OnMainRecordStop());
		assert(state.active);
		assert(state.IsLinked());
		// Main stream stops -> now stop vertical recording.
		assert(state.OnMainStreamStop());
		state.Reset();
		assert(!state.active);
	}
	{
		// Case 3: Manual vertical recording survives linked main stream & record stops.
		PortraitCanvasConfig cfg;
		cfg.enabled = true;
		cfg.recordWithMainStream = true;
		cfg.recordWithMainRecord = true;
		CompanionRecordState state;

		assert(state.OnManualStart(cfg));
		state.MarkStarted();
		assert(!state.IsLinked());
		assert(!state.OnMainStreamStart(cfg));
		assert(!state.OnMainRecordStart(cfg));
		assert(!state.OnMainRecordStop());
		assert(!state.OnMainStreamStop());
		assert(state.active);
		state.Reset();
		assert(!state.active);
	}
	{
		// Case 4: Failed start rolls back trigger ownership cleanly.
		PortraitCanvasConfig cfg;
		cfg.enabled = true;
		cfg.recordWithMainStream = true;
		CompanionRecordState state;

		assert(state.OnMainStreamStart(cfg));
		state.MarkStartFailed(CompanionRecordTrigger::LinkedMainStream);
		assert(!state.active);
		assert(!state.linkedByMainStream);
		assert(!state.OnMainStreamStop());
	}
	{
		// Case 5: Disabled companion canvas never triggers recording.
		PortraitCanvasConfig cfg;
		cfg.enabled = false;
		cfg.recordWithMainStream = true;
		cfg.recordWithMainRecord = true;
		CompanionRecordState state;

		assert(!state.OnManualStart(cfg));
		assert(!state.OnMainStreamStart(cfg));
		assert(!state.OnMainRecordStart(cfg));
	}

	// Dual status bar companion record timer formatting (#7469).
	assert(FormatCompanionRecordTime(0, false, false) == "00:00:00");
	assert(FormatCompanionRecordTime(2538, false, true) == "00:42:18 (Linked)");
	assert(FormatCompanionRecordTime(65, true, false) == "00:01:05 (PAUSED)");
	assert(FormatCompanionRecordTime(65, true, true) == "00:01:05 (PAUSED, Linked)");

	// Conflicting third-party vertical plugin detection & non-destructive deferral (#7475).
	assert(DetectConflictingVerticalPluginMatch("vertical-canvas", nullptr, nullptr) ==
	       ConflictingVerticalPlugin::AitumVertical);
	assert(DetectConflictingVerticalPluginMatch(nullptr, "vertical-canvas.so", nullptr) ==
	       ConflictingVerticalPlugin::AitumVertical);
	assert(DetectConflictingVerticalPluginMatch(nullptr, "Vertical-Canvas.DLL", nullptr) ==
	       ConflictingVerticalPlugin::AitumVertical);
	assert(DetectConflictingVerticalPluginMatch(nullptr, "vertical-canvas.plugin", nullptr) ==
	       ConflictingVerticalPlugin::AitumVertical);
	assert(DetectConflictingVerticalPluginMatch(nullptr,
						    "/opt/plugins/vertical-canvas/Contents/MacOS/vertical-canvas",
						    nullptr) == ConflictingVerticalPlugin::AitumVertical);
	assert(DetectConflictingVerticalPluginMatch(nullptr, "renamed-plugin.so",
						    "a532a044-39bd-438f-885a-960bfdfc5475") ==
	       ConflictingVerticalPlugin::AitumVertical);
	assert(DetectConflictingVerticalPluginMatch(nullptr, "renamed-plugin.dll",
						    "A532A044-39BD-438F-885A-960BFDFC5475") ==
	       ConflictingVerticalPlugin::AitumVertical);
	assert(DetectConflictingVerticalPluginMatch("aitum-stream-suite", nullptr, nullptr) ==
	       ConflictingVerticalPlugin::AitumStreamSuite);
	assert(DetectConflictingVerticalPluginMatch(nullptr, "Aitum-Stream-Suite.dll", nullptr) ==
	       ConflictingVerticalPlugin::AitumStreamSuite);
	assert(DetectConflictingVerticalPluginMatch("obs-ffmpeg", "obs-ffmpeg.so",
						    "00000000-0000-0000-0000-000000000000") ==
	       ConflictingVerticalPlugin::None);
	assert(DetectConflictingVerticalPluginMatch(nullptr, nullptr, nullptr) == ConflictingVerticalPlugin::None);
	assert(DetectConflictingVerticalPluginMatch("", "", "") == ConflictingVerticalPlugin::None);
	assert(std::string(ConflictingVerticalPluginDisplayName(ConflictingVerticalPlugin::AitumVertical)) ==
	       "Aitum Vertical");
	assert(std::string(ConflictingVerticalPluginDisplayName(ConflictingVerticalPlugin::AitumStreamSuite)) ==
	       "Aitum Stream Suite");
	assert(std::string(ConflictingVerticalPluginDisplayName(ConflictingVerticalPlugin::None)).empty());

	// Non-destructive effective-enabled gating preserves saved PortraitCanvasConfig (#7475).
	{
		PortraitCanvasConfig saved;
		saved.enabled = true;
		saved.recordWithMainStream = true;
		saved.recordWithMainRecord = true;

		assert(IsCompanionCanvasEffectivelyEnabled(saved, false));
		assert(!IsCompanionCanvasEffectivelyEnabled(saved, true));

		PortraitCanvasConfig deferred = EffectivePortraitCanvasConfig(saved, true);
		assert(!deferred.enabled);
		assert(deferred.recordWithMainStream);
		assert(deferred.recordWithMainRecord);
		assert(saved.enabled);

		CompanionRecordState state;
		assert(!state.OnManualStart(deferred));
		assert(!state.OnMainStreamStart(deferred));
		assert(!state.OnMainRecordStart(deferred));
	}
	return 0;
}
