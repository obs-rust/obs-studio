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

	// Vertical streaming & per-canvas output settings helpers (#7470).
	{
		PortraitCanvasConfig cfg;
		assert(!cfg.streamWithMainStream);
		assert(cfg.recEncoderId.empty());
		assert(cfg.recBitrateKbps == 0);
		assert(cfg.recFormat.empty());
		assert(cfg.recPath.empty());
		assert(cfg.streamServerUrl.empty());
		assert(cfg.streamKey.empty());
		assert(cfg.streamEncoderId.empty());
		assert(cfg.streamBitrateKbps == 6000);
		assert(cfg.streamAudioTrack == 1);

		// URL validation for independent vertical RTMP/RTMPS destinations.
		assert(IsValidCompanionStreamUrl("rtmp://a.rtmp.youtube.com/live2"));
		assert(IsValidCompanionStreamUrl("rtmps://live-api-s.facebook.com:443/rtmp/"));
		assert(IsValidCompanionStreamUrl("RTMP://push.tiktok.example/live"));
		assert(!IsValidCompanionStreamUrl(""));
		assert(!IsValidCompanionStreamUrl("   "));
		assert(!IsValidCompanionStreamUrl("rtmp://"));
		assert(!IsValidCompanionStreamUrl("https://example.com/live"));
		assert(!IsValidCompanionStreamUrl("not-a-url"));

		// Encoder inheritance vs explicit override.
		assert(ResolveCompanionEncoderId("", "ffmpeg_nvenc") == "ffmpeg_nvenc");
		assert(ResolveCompanionEncoderId("obs_x264", "ffmpeg_nvenc") == "obs_x264");
		assert(ResolveCompanionEncoderId("", nullptr) == "obs_x264");
		assert(ResolveCompanionEncoderId("", "") == "obs_x264");

		// Bitrate & audio track clamping.
		assert(ClampCompanionBitrateKbps(0, 6000) == 6000);
		assert(ClampCompanionBitrateKbps(100, 6000) == 500);
		assert(ClampCompanionBitrateKbps(8000, 6000) == 8000);
		assert(ClampCompanionBitrateKbps(999999, 6000) == 50000);
		assert(ClampCompanionAudioTrack(0) == 1);
		assert(ClampCompanionAudioTrack(1) == 1);
		assert(ClampCompanionAudioTrack(6) == 6);
		assert(ClampCompanionAudioTrack(9) == 6);

		// Format -> muxer output ID mapping.
		assert(ResolveCompanionOutputIdForFormat("hybrid_mp4") == "mp4_output");
		assert(ResolveCompanionOutputIdForFormat("hybrid_mov") == "mov_output");
		assert(ResolveCompanionOutputIdForFormat("mkv") == "ffmpeg_muxer");
		assert(ResolveCompanionOutputIdForFormat("") == "ffmpeg_muxer");

		// Dual status bar stream timer formatting.
		assert(FormatCompanionStreamTime(0, false) == "00:00:00");
		assert(FormatCompanionStreamTime(2538, false) == "00:42:18");
		assert(FormatCompanionStreamTime(2538, true) == "00:42:18 (Linked)");

		// CompanionStreamState linked vs manual ownership.
		cfg.enabled = true;
		cfg.streamWithMainStream = true;
		CompanionStreamState s;
		assert(s.OnMainStreamStart(cfg));
		s.MarkStarted();
		assert(s.active);
		assert(s.IsLinked());
		assert(s.OnMainStreamStop());
		s.Reset();
		assert(!s.active);

		// Manual vertical stream survives Main stream stop.
		assert(s.OnManualStart(cfg));
		s.MarkStarted();
		assert(!s.IsLinked());
		assert(!s.OnMainStreamStart(cfg));
		assert(!s.OnMainStreamStop());
		assert(s.active);
		s.Reset();

		// Failed linked start rolls back cleanly.
		assert(s.OnMainStreamStart(cfg));
		s.MarkStartFailed(false);
		assert(!s.active);
		assert(!s.linkedByMainStream);
		assert(!s.OnMainStreamStop());

		// Deferred config suppresses both manual and linked vertical streams.
		PortraitCanvasConfig deferred = EffectivePortraitCanvasConfig(cfg, true);
		assert(!s.OnManualStart(deferred));
		assert(!s.OnMainStreamStart(deferred));
	}

	// Independent Vertical Canvas scenes, composition modes & Main <-> Vertical scene linking (#7471).
	{
		PortraitCanvasConfig cfg;
		// Existing profiles default to Mirror mode with scene linking disabled.
		assert(cfg.compositionMode == CompanionCompositionMode::Mirror);
		assert(!cfg.linkScenesToMain);
		assert(CompanionCompositionModeFromSaved(0) == CompanionCompositionMode::Mirror);
		assert(CompanionCompositionModeFromSaved(1) == CompanionCompositionMode::IndependentScenes);
		assert(CompanionCompositionModeFromSaved(-1) == CompanionCompositionMode::Mirror);
		assert(CompanionCompositionModeFromSaved(99) == CompanionCompositionMode::Mirror);

		// UUID-based Main -> Vertical scene link mapping.
		CompanionSceneLinkMap links;
		assert(links.Empty());
		links.SetLink("main-gameplay", "vert-gameplay");
		links.SetLink("main-chatting", "vert-facecam");
		links.SetLink("main-brb", "vert-facecam");
		assert(links.Size() == 3);
		assert(links.ResolveVerticalForMain("main-gameplay") == "vert-gameplay");
		assert(links.ResolveVerticalForMain("main-unmapped").empty());
		assert(links.IsVerticalLinked("vert-gameplay"));
		assert(links.IsVerticalLinked("vert-facecam"));
		assert(!links.IsVerticalLinked("vert-unused"));
		assert(links.MainScenesLinkedTo("vert-facecam").size() == 2);

		// Clearing with empty vertical UUID removes the mapping.
		links.SetLink("main-brb", "");
		assert(links.Size() == 2);
		assert(links.ResolveVerticalForMain("main-brb").empty());

		// Resolution of linked vertical scene switch on Main scene change.
		cfg.enabled = true;
		cfg.compositionMode = CompanionCompositionMode::Mirror;
		cfg.linkScenesToMain = true;
		// Mirror mode ignores scene links.
		assert(ResolveLinkedVerticalSceneOnMainSwitch(cfg, links, "main-gameplay", "vert-facecam").empty());

		cfg.compositionMode = CompanionCompositionMode::IndependentScenes;
		cfg.linkScenesToMain = false;
		// Link toggle off ignores scene links.
		assert(ResolveLinkedVerticalSceneOnMainSwitch(cfg, links, "main-gameplay", "vert-facecam").empty());

		cfg.linkScenesToMain = true;
		// Switching to a linked Main scene resolves to the mapped Vertical scene UUID.
		assert(ResolveLinkedVerticalSceneOnMainSwitch(cfg, links, "main-gameplay", "vert-facecam") ==
		       "vert-gameplay");
		// Disabled companion canvas ignores scene links.
		cfg.enabled = false;
		assert(ResolveLinkedVerticalSceneOnMainSwitch(cfg, links, "main-gameplay", "vert-facecam").empty());
		cfg.enabled = true;
		// Already on the target Vertical scene is a no-op.
		assert(ResolveLinkedVerticalSceneOnMainSwitch(cfg, links, "main-gameplay", "vert-gameplay").empty());
		// Unmapped Main scene stays on the current Vertical scene (returns empty).
		assert(ResolveLinkedVerticalSceneOnMainSwitch(cfg, links, "main-unmapped", "vert-gameplay").empty());

		// Deleting a Main scene cleans up its link entry.
		assert(links.RemoveMainScene("main-gameplay") == 1);
		assert(links.ResolveVerticalForMain("main-gameplay").empty());
		assert(!links.IsVerticalLinked("vert-gameplay"));

		// Deleting a Vertical scene cleans up all Main scenes pointing to it.
		links.SetLink("main-a", "vert-facecam");
		assert(links.RemoveVerticalScene("vert-facecam") == 2);
		assert(links.Empty());

		// PruneMissing drops stale UUIDs while retaining valid ones.
		links.SetLink("main-1", "vert-1");
		links.SetLink("main-2", "vert-stale");
		links.SetLink("main-stale", "vert-1");
		const std::unordered_set<std::string> validMain = {"main-1", "main-2"};
		const std::unordered_set<std::string> validVert = {"vert-1"};
		assert(links.PruneMissing(validMain, validVert) == 2);
		assert(links.Size() == 1);
		assert(links.ResolveVerticalForMain("main-1") == "vert-1");

		// Unique vertical scene name generation avoids collisions and defaults empty base.
		const std::vector<std::string> existing = {"Vertical Scene", "Vertical Scene 2"};
		assert(UniqueCompanionSceneName("", existing) == "Vertical Scene 3");
		assert(UniqueCompanionSceneName("Vertical Scene", {}) == "Vertical Scene");
		assert(UniqueCompanionSceneName("Vertical Scene", existing) == "Vertical Scene 3");
		assert(UniqueCompanionSceneName("V: Gameplay", existing) == "V: Gameplay");

		// Saved vertical scene order preservation + duplicate dedup + appending newly discovered scenes.
		const std::vector<std::string> savedOrder = {"v2", "v-gone", "v2", "v1"};
		const std::vector<std::string> liveUuids = {"v1", "v2", "v3"};
		const std::vector<std::string> ordered = OrderCompanionSceneUuids(savedOrder, liveUuids);
		assert(ordered.size() == 3);
		assert(ordered[0] == "v2");
		assert(ordered[1] == "v1");
		assert(ordered[2] == "v3");
	}

	// Interactive Vertical Canvas preview coordinate/snap math & scene-provider indirection (#7472).
	{
		// 1080x1920 companion canvas inside a 300x400 dock display (alongside a 1920x1080 main canvas).
		const CompanionPreviewViewport vp = ComputeCompanionPreviewViewport(1080, 1920, 300, 400);
		assert(vp.baseWidth == 1080);
		assert(vp.baseHeight == 1920);
		// Scale constrained by height: 400 / 1920 = 0.208333..., width = 225, x = (300 - 225) / 2 = 37
		assert(vp.scale > 0.20f && vp.scale < 0.21f);
		assert(vp.x == 37);
		assert(vp.y == 0);

		// Screen-to-canvas coordinate conversion (pixelRatio = 1.0 and HiDPI 2.0).
		float cx = 0.0f;
		float cy = 0.0f;
		CompanionScreenToCanvasPos(37.0f, 0.0f, 1.0f, vp, cx, cy);
		assert(cx > -1.0f && cx < 1.0f);
		assert(cy > -1.0f && cy < 1.0f);

		// Center of display (150, 200) maps near center of 1080x1920 (540, 960).
		CompanionScreenToCanvasPos(150.0f, 200.0f, 1.0f, vp, cx, cy);
		assert(cx > 530.0f && cx < 550.0f);
		assert(cy > 950.0f && cy < 970.0f);

		// HiDPI pixelRatio = 2.0: physical viewport x=74, scale=0.416667 -> logical (150, 200) still maps to ~(540, 960).
		const CompanionPreviewViewport hiVp = ComputeCompanionPreviewViewport(1080, 1920, 600, 800);
		CompanionScreenToCanvasPos(150.0f, 200.0f, 2.0f, hiVp, cx, cy);
		assert(cx > 530.0f && cx < 550.0f);
		assert(cy > 950.0f && cy < 970.0f);

		// Edge & center snapping uses 1080x1920 companion canvas dimensions, NOT 1920x1080 main canvas.
		float dx = 0.0f;
		float dy = 0.0f;
		// Right edge near 1080 (at 1074) snaps +6px to 1080; bottom edge near 1920 (at 1915) snaps +5px to 1920.
		CompanionCanvasEdgeSnapOffset(500.0f, 1200.0f, 1074.0f, 1915.0f, 1080, 1920, 10.0f, dx, dy);
		assert(dx > 5.5f && dx < 6.5f);
		assert(dy > 4.5f && dy < 5.5f);

		// Center snap: box centered at (544, 955) snaps (-4, +5) to (540, 960).
		CompanionCanvasEdgeSnapOffset(444.0f, 855.0f, 644.0f, 1055.0f, 1080, 1920, 10.0f, dx, dy);
		assert(dx > -4.5f && dx < -3.5f);
		assert(dy > 4.5f && dy < 5.5f);

		// Far from edges/center: no snap.
		CompanionCanvasEdgeSnapOffset(200.0f, 200.0f, 400.0f, 400.0f, 1080, 1920, 10.0f, dx, dy);
		assert(dx == 0.0f && dy == 0.0f);

		// Interactive editing enabled ONLY in IndependentScenes mode when enabled & not deferred.
		PortraitCanvasConfig cfg;
		cfg.enabled = true;
		cfg.compositionMode = CompanionCompositionMode::Mirror;
		assert(!ShouldEnableCompanionPreviewEditing(cfg, false));
		cfg.compositionMode = CompanionCompositionMode::IndependentScenes;
		assert(ShouldEnableCompanionPreviewEditing(cfg, false));
		assert(!ShouldEnableCompanionPreviewEditing(cfg, true));
		cfg.enabled = false;
		assert(!ShouldEnableCompanionPreviewEditing(cfg, false));

		// CanvasSceneProvider indirection: custom provider targets vertical scene without mutating Main.
		std::string mainScene = "Main Gameplay";
		std::string vertScene = "V: Gameplay + Cam";
		CanvasSceneProvider<std::string> defaultProvider([&]() { return mainScene; });
		assert(defaultProvider.Get() == "Main Gameplay");

		CanvasSceneProvider<std::string> companionProvider([&]() { return mainScene; });
		companionProvider.SetOverride([&]() { return vertScene; });
		assert(companionProvider.HasOverride());
		assert(companionProvider.Get() == "V: Gameplay + Cam");
		assert(defaultProvider.Get() == "Main Gameplay");
		vertScene = "V: Full Facecam";
		assert(companionProvider.Get() == "V: Full Facecam");
		assert(mainScene == "Main Gameplay");
	}
	return 0;
}
