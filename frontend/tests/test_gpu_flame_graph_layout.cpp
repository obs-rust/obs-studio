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
	const auto layout = ComputeLayout(snap, 1000.0, false, {}, 25.0);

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

int main()
{
	test_activation_policy_truth_table();
	test_icicle_layout_hit_test_zoom_and_6894_lanes();

	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_gpu_flame_graph_layout: ok");
	return 0;
}
