#include "../utility/GpuFlameGraphLayout.hpp"

#include <cmath>
#include <cstdio>

static int failures;

static void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

static void test_activation_policy_truth_table()
{
	using namespace GpuFlameGraphLayout;

	// Only activates when expanded && shown && !paused && gpuPassTimersSupported.
	for (int e = 0; e <= 1; ++e) {
		for (int s = 0; s <= 1; ++s) {
			for (int p = 0; p <= 1; ++p) {
				for (int c = 0; c <= 1; ++c) {
					const bool active = ShouldActivateLiveProfiler(e != 0, s != 0, p != 0, c != 0);
					const bool expected = (e != 0) && (s != 0) && (p == 0) && (c != 0);
					check(active == expected, "activation truth table cell");
					check(PollIntervalMs(active) == (expected ? kLivePollIntervalMs : 0),
					      "poll interval is 0 when inactive and 100ms when active");
				}
			}
		}
	}
}

static void test_icicle_layout_hit_test_zoom_and_6894_lanes()
{
	using namespace GpuFlameGraphLayout;

	FlameSnapshot snap;
	snap.active = true;
	snap.consumers = 1;
	snap.frameBudgetNs = 16666667;
	snap.totalGpuNs = 8000000;
	snap.adapterId = "luid:0000:0001";

	PassNode filter;
	filter.name = "Blur";
	filter.kind = "filter";
	filter.adapterId = "luid:0000:0001";
	filter.totalNs = 2000000;
	filter.selfNs = 2000000;

	PassNode webcam;
	webcam.name = "Webcam";
	webcam.kind = "source";
	webcam.adapterId = "luid:0000:0001";
	webcam.totalNs = 5000000;
	webcam.selfNs = 3000000;
	webcam.gpuMemoryBytes = 10485760;
	webcam.gpuResources = 2;
	webcam.children = {filter};

	PassNode canvas;
	canvas.name = "Canvas Composite";
	canvas.kind = "canvas_composite";
	canvas.adapterId = "luid:0000:0001";
	canvas.totalNs = 6000000;
	canvas.selfNs = 1000000;
	canvas.children = {webcam};

	PassNode display;
	display.name = "Display Render";
	display.kind = "display_render";
	display.adapterId = "luid:0000:0001";
	display.totalNs = 2000000;
	display.selfNs = 2000000;

	snap.passes = {canvas, display};
	snap.encodeLane = {EncodeSpan{"NVENC H.264", "obs-ffmpeg", "luid:0000:0002", "hardware_encode", 3000000,
				      3000000, 3500000, 1}};
	snap.crossAdapterTransfer =
		CrossAdapterTransfer{"luid:0000:0001", "luid:0000:0002", 450000, 1280.0, 0, "d3d12_copy"};

	const LayoutMetrics m;
	const auto layout = ComputeLayout(snap, 1000.0, false, {}, 25.0, ScaleMode::FrameBudget);

	check(layout.graphicsRows == 4, "4 graphics rows (Frame Root -> Stages -> Source -> Filter)");
	check(layout.budgetX > 800.0 && layout.budgetX < 1000.0, "frame budget marker lies inside horizontal scale");
	check(layout.hasEncodeLane && layout.encodeBars.size() == 1, "parallel Hardware Encode lane laid out");
	check(layout.hasTransferLane && layout.transferBar.has_value(),
	      "#6894 CrossAdapterTransfer lane laid out automatically");
	check(layout.transferBar->name.find("d3d12_copy") != std::string::npos, "transfer bar includes transport tag");

	// Hit-test Webcam on row 2 (topPadding + 2 * (rowHeight + rowGap) + 5)
	const double rowStep = m.rowHeight + m.rowGap;
	const LayoutBar *hitCam = HitTest(layout, 50.0, m.topPadding + 2.0 * rowStep + 5.0, m);
	check(hitCam != nullptr && hitCam->name == "Webcam", "HitTest finds Webcam bar on row 2");
	check(hitCam != nullptr && hitCam->zoomable && hitCam->path.size() == 2, "Webcam path supports subtree zoom");

	if (hitCam != nullptr) {
		const std::string readout = FormatHoverReadout(*hitCam);
		check(readout.find("Webcam") != std::string::npos, "hover readout names span");
		check(readout.find("VRAM: 10.0 MB") != std::string::npos, "hover readout shows VRAM");
		check(readout.find("GPU: luid:0000:0001") != std::string::npos, "hover readout shows adapter");

		// Zoom into Webcam subtree -> Webcam becomes row 0 spanning full width, Blur is row 1.
		const auto zoomed = ComputeLayout(snap, 1000.0, false, hitCam->path);
		check(zoomed.graphicsRows == 2, "zoomed subtree has 2 rows (Webcam -> Blur)");
		check(zoomed.graphicsBars.size() == 2, "zoomed subtree contains only Webcam and Blur");
		check(std::fabs(zoomed.graphicsBars[0].width - 1000.0) < 0.5, "zoomed root spans full canvas width");
		check(zoomed.graphicsBars[1].name == "Blur", "child filter appears under zoomed root");
	}

	// Hit-test Hardware Encode lane & Cross-GPU Transfer lane
	const double graphicsBottom = m.topPadding + static_cast<double>(layout.graphicsRows) * rowStep;
	const double encY = graphicsBottom + m.dividerHeight + 5.0;
	const LayoutBar *hitEnc = HitTest(layout, 10.0, encY, m);
	check(hitEnc != nullptr && hitEnc->lane == "hardware_encode", "HitTest finds Hardware Encode lane");

	const double xferY = graphicsBottom + m.dividerHeight + rowStep + m.dividerHeight + 5.0;
	const LayoutBar *hitXfer = HitTest(layout, 5.0, xferY, m);
	check(hitXfer != nullptr && hitXfer->lane == "cross_adapter_transfer",
	      "HitTest finds CrossAdapterTransfer lane");
}

/* #7272: a real frame on a fast GPU (0.34 ms of a 33.3 ms budget at 30 fps,
 * as measured on an RTX 2080 Ti) must stay readable. */
static GpuFlameGraphLayout::FlameSnapshot LightFrameSnapshot()
{
	using namespace GpuFlameGraphLayout;
	FlameSnapshot snap;
	snap.active = true;
	snap.consumers = 1;
	snap.frameIndex = 42;
	snap.frameBudgetNs = 33333333;
	snap.totalGpuNs = 340000;

	PassNode camera;
	camera.name = "Sony A6100";
	camera.kind = "source";
	camera.totalNs = 120000;
	camera.selfNs = 120000;

	PassNode scene;
	scene.name = "CAM";
	scene.kind = "scene";
	scene.totalNs = 150000;
	scene.selfNs = 30000;
	scene.children = {camera};

	PassNode composite;
	composite.name = "Canvas Composite";
	composite.kind = "canvas_composite";
	composite.totalNs = 200000;
	composite.selfNs = 50000;
	composite.children = {scene};

	PassNode convert;
	convert.name = "Color Convert";
	convert.kind = "color_convert";
	convert.totalNs = 140000;
	convert.selfNs = 140000;

	snap.passes = {composite, convert};
	return snap;
}

static void test_fit_scale_keeps_light_frame_readable()
{
	using namespace GpuFlameGraphLayout;
	const FlameSnapshot snap = LightFrameSnapshot();

	const auto fit = ComputeLayout(snap, 1000.0, false);
	check(!fit.waiting, "a timed frame is not waiting");
	check(!fit.graphicsBars.empty() && fit.graphicsBars[0].name == "OBS Graphics Render",
	      "fit scale: frame root comes first");
	check(!fit.graphicsBars.empty() && fit.graphicsBars[0].width >= 800.0,
	      "fit scale: a 0.34 ms frame fills most of the width");
	check(fit.budgetX < 0.0, "fit scale: a 33.3 ms budget lies off a 0.37 ms axis, so no marker");
	for (const auto &bar : fit.graphicsBars) {
		check(bar.kind != "idle", "fit scale: no unused-budget bar");
	}
	bool compositeWide = false;
	for (const auto &bar : fit.graphicsBars) {
		if (bar.name == "Canvas Composite") {
			compositeWide = bar.width >= 400.0;
		}
	}
	check(compositeWide, "fit scale: Canvas Composite (59% of OBS GPU time) is wide enough to label");

	const auto budget = ComputeLayout(snap, 1000.0, false, {}, std::nullopt, ScaleMode::FrameBudget);
	check(budget.budgetX > 800.0 && budget.budgetX < 1000.0, "budget scale keeps the budget marker");
	bool unused = false;
	for (const auto &bar : budget.graphicsBars) {
		if (bar.kind == "idle") {
			unused = bar.name == "Unused frame budget";
		}
	}
	check(unused, "budget scale: headroom bar is named Unused frame budget");
}

static void test_empty_snapshot_is_waiting()
{
	using namespace GpuFlameGraphLayout;
	FlameSnapshot snap;
	snap.active = true;
	snap.consumers = 1;
	snap.frameBudgetNs = 33333333;

	for (const ScaleMode mode : {ScaleMode::FitWork, ScaleMode::FrameBudget}) {
		const auto layout = ComputeLayout(snap, 1000.0, true, {}, std::nullopt, mode);
		check(layout.waiting, "no timed passes yet: layout reports waiting");
		check(layout.graphicsBars.empty(), "waiting: no fake root or idle bar");
	}
	check(FormatHeadline(snap, true).empty() == false, "waiting: headline still says something");
}

static void test_idle_encoders_are_left_out()
{
	using namespace GpuFlameGraphLayout;
	FlameSnapshot snap = LightFrameSnapshot();
	EncodeSpan idle;
	idle.name = "obs_x264";
	check(IsIdleEncoder(idle), "an encoder with no calls and no time is idle");

	snap.encodeLane = {idle};
	const auto none = ComputeLayout(snap, 1000.0, true);
	check(!none.hasEncodeLane && none.encodeBars.empty(), "only idle encoders: no Hardware Encode lane");

	EncodeSpan busy;
	busy.name = "NVENC H.264";
	busy.frameNs = 900000;
	busy.emaNs = 850000;
	busy.calls = 1;
	check(!IsIdleEncoder(busy), "an encoder that encoded is not idle");
	snap.encodeLane = {idle, busy};
	const auto one = ComputeLayout(snap, 1000.0, true);
	check(one.hasEncodeLane && one.encodeBars.size() == 1 && one.encodeBars[0].name == "NVENC H.264",
	      "the lane shows the busy encoder only");
}

static void test_top_passes_rank_by_self_time()
{
	using namespace GpuFlameGraphLayout;
	const FlameSnapshot snap = LightFrameSnapshot();
	const auto rows = TopPasses(snap, false, 3);
	check(rows.size() == 3, "TopPasses honours the limit");
	if (rows.size() == 3) {
		check(rows[0].name == "Color Convert" && rows[0].selfNs == 140000, "most self time first");
		check(rows[1].name == "Sony A6100" && rows[1].parent == "CAM", "rows name their parent pass");
		check(rows[2].name == "Canvas Composite", "third by self time");
		check(std::fabs(rows[0].sharePercent - (140000.0 * 100.0 / 340000.0)) < 0.01,
		      "share is self time over OBS GPU time");
	}

	const std::string headline = FormatHeadline(snap, false);
	check(headline.find("0.34 ms") != std::string::npos, "headline states OBS GPU time");
	check(headline.find("1.0%") != std::string::npos, "headline states the share of the frame budget");
	check(headline.find("33.3 ms") != std::string::npos, "headline states the frame budget");
}

int main()
{
	test_activation_policy_truth_table();
	test_icicle_layout_hit_test_zoom_and_6894_lanes();
	test_fit_scale_keeps_light_frame_readable();
	test_empty_snapshot_is_waiting();
	test_idle_encoders_are_left_out();
	test_top_passes_rank_by_self_time();

	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_gpu_flame_graph_layout: ok");
	return 0;
}
