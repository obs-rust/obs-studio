#include "../utility/GpuStatusViewModel.hpp"

#include <cstdio>
#include <string>

static int failures;

static void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

static bool has_line_containing(const std::vector<std::string> &lines, const std::string &needle)
{
	for (const auto &line : lines) {
		if (line.find(needle) != std::string::npos) {
			return true;
		}
	}
	return false;
}

static void test_windows_full_pdh_capability_gating()
{
	using namespace GpuStatusViewModel;

	ReportModel model;
	model.capabilities.multiGpuEnumeration = true;
	model.capabilities.wholeGpuUtilization = true;
	model.capabilities.perProcessUtilization = true;
	model.capabilities.topExternalProcesses = true;
	model.capabilities.engines.render3d = true;
	model.capabilities.engines.videoEncode = true;
	model.capabilities.engines.copy = true;
	model.capabilities.vramUsage = true;
	model.capabilities.vramBudget = true;
	model.capabilities.idleDgpuDetection = true;
	model.capabilities.scope = "full_system";
	model.idleDgpuAdvisory = true;

	AdapterSnapshot igpu;
	igpu.index = 0;
	igpu.name = "Intel Iris Xe";
	igpu.role = "integrated";
	igpu.roles = {true, true, true};
	igpu.utilization = 99;
	igpu.obsUtilization = 62;
	igpu.engines.render3d = 88;
	igpu.engines.videoEncode = 44;
	igpu.engines.copy = 12;
	igpu.vram = VramMetrics{775ULL * 1024 * 1024, 2ULL * 1024 * 1024 * 1024, 920ULL * 1024 * 1024,
				1000ULL * 1024 * 1024};
	igpu.topProcesses = {
		ProcessUsage{100, "obs64.exe", 62, 920ULL * 1024 * 1024, true},
		ProcessUsage{200, "game.exe", 37, 400ULL * 1024 * 1024, false},
	};

	AdapterSnapshot dgpu;
	dgpu.index = 1;
	dgpu.name = "NVIDIA RTX 4070";
	dgpu.role = "discrete";
	dgpu.utilization = 2;

	model.gpus = {igpu, dgpu};

	auto lines = BuildTooltipLines(model);
	check(has_line_containing(lines, "Intel Iris Xe [OBS]"), "tooltip header includes active GPU and [OBS]");
	check(has_line_containing(lines, "Total: 99% (OBS: 62% · Other: 37%)"),
	      "Windows PDH shows per-process breakdown");
	check(has_line_containing(lines, "3D: 88% · Video Encode: 44% · Copy: 12%"),
	      "Windows PDH shows supported 3D/VideoEncode/Copy engines");
	check(has_line_containing(lines, "VRAM budget pressure (92%)"), "VRAM budget pressure warns when near 100%");
	check(has_line_containing(lines, "★ [iGPU] Intel Iris Xe — 99%"), "multi-GPU list marks active iGPU");
	check(has_line_containing(lines, "[dGPU] NVIDIA RTX 4070 — 2%"), "multi-GPU list shows idle dGPU");
	check(has_line_containing(lines, "Advisory:"), "idle-dGPU advisory line included");

	auto plan = ComputeDialogPlan(model);
	check(plan.showIdleDgpuBanner, "Windows idle-dGPU shows banner");
	check(plan.showSystemGpusCard, "Windows shows System GPUs card");
	check(plan.showEnginesCard, "Windows shows Engines card");
	check(plan.showTopConsumersCard && plan.showTopProcessRows, "Windows shows Top Consumers rows");
	check(!plan.showScopeNotice, "full_system scope hides scope caveat");
}

static void test_linux_amd_fdinfo_and_flatpak_sandboxed()
{
	using namespace GpuStatusViewModel;

	// Native Linux AMD + fdinfo (same_user + videoUnified)
	ReportModel native;
	native.capabilities.wholeGpuUtilization = true;
	native.capabilities.perProcessUtilization = true;
	native.capabilities.topExternalProcesses = true;
	native.capabilities.engines.render3d = true;
	native.capabilities.engines.videoUnified = true;
	native.capabilities.vramUsage = true;
	native.capabilities.scope = "same_user";

	AdapterSnapshot amd;
	amd.name = "AMD Radeon RX 7900 XT";
	amd.role = "discrete";
	amd.roles = {true, true, true};
	amd.utilization = 48;
	amd.obsUtilization = 18;
	amd.engines.render3d = 45;
	amd.engines.videoUnified = 22;
	amd.vram =
		VramMetrics{2ULL * 1024 * 1024 * 1024, 20ULL * 1024 * 1024 * 1024, 512ULL * 1024 * 1024, std::nullopt};
	amd.topProcesses = {ProcessUsage{42, "obs", 18, 512ULL * 1024 * 1024, true}};
	native.gpus = {amd};

	auto nativeLines = BuildTooltipLines(native);
	check(has_line_containing(nativeLines, "Video (Enc/Dec): 22%"), "AMD vcn_unified renders as Video (Enc/Dec)");
	check(has_line_containing(nativeLines, "Same-user processes only"), "Linux same_user scope notice shown");

	// Flatpak sandboxed: no top external processes, no per-process breakdown
	ReportModel flatpak;
	flatpak.capabilities.wholeGpuUtilization = true;
	flatpak.capabilities.perProcessUtilization = false;
	flatpak.capabilities.topExternalProcesses = false;
	flatpak.capabilities.scope = "self_only_sandboxed";

	AdapterSnapshot fpGpu;
	fpGpu.name = "Intel UHD Graphics";
	fpGpu.role = "integrated";
	fpGpu.roles = {true, true, true};
	fpGpu.utilization = 31;
	flatpak.gpus = {fpGpu};

	auto fpLines = BuildTooltipLines(flatpak);
	check(has_line_containing(fpLines, "Whole GPU: 31% (OBS only (sandboxed))"),
	      "Flatpak sandboxed degrades cleanly with scope note");

	auto fpPlan = ComputeDialogPlan(flatpak);
	check(!fpPlan.showEnginesCard, "Flatpak without engine breakdown hides Engines card");
	check(!fpPlan.showTopProcessRows, "Flatpak hides external process rows");
	check(fpPlan.showTopConsumersCard && fpPlan.showScopeNotice, "Flatpak still surfaces scope notice");
}

static void test_macos_apple_silicon_excludes_media_engine()
{
	using namespace GpuStatusViewModel;

	ReportModel mac;
	mac.capabilities.wholeGpuUtilization = true;
	mac.capabilities.perProcessUtilization = true;
	mac.capabilities.topExternalProcesses = true;
	mac.capabilities.engines.render3d = true;
	mac.capabilities.engines.tiler = true;
	mac.capabilities.vramUsage = true;
	mac.capabilities.scope = "excludes_media_engine";

	AdapterSnapshot apple;
	apple.name = "Apple M3 Max";
	apple.role = "integrated";
	apple.roles = {true, true, true};
	apple.utilization = 40;
	apple.obsUtilization = 15;
	apple.engines.render3d = 38;
	apple.engines.tiler = 19;
	apple.topProcesses = {ProcessUsage{7, "OBS", 15, std::nullopt, true}};
	mac.gpus = {apple};

	auto lines = BuildTooltipLines(mac);
	check(has_line_containing(lines, "Renderer: 38% · Tiler: 19%"),
	      "Apple Silicon uses Renderer + Tiler labels via capabilities.engines.tiler (zero #ifdef)");
	check(has_line_containing(lines, "excludes Media Engine"), "ExcludesMediaEngine caveat surfaced");
}

static void test_6894_split_pipeline_roles_badges()
{
	using namespace GpuStatusViewModel;

	ReportModel split;
	split.capabilities.multiGpuEnumeration = true;
	split.capabilities.wholeGpuUtilization = true;
	split.capabilities.crossAdapterTransfer = true;
	split.capabilities.scope = "full_system";

	AdapterSnapshot gpuA;
	gpuA.index = 0;
	gpuA.name = "Intel UHD 770";
	gpuA.role = "integrated";
	gpuA.roles = {true, false, false}; // Capture only
	gpuA.utilization = 24;

	AdapterSnapshot gpuB;
	gpuB.index = 1;
	gpuB.name = "NVIDIA RTX 4080";
	gpuB.role = "discrete";
	gpuB.roles = {false, true, true}; // Composite + Encode
	gpuB.utilization = 51;

	split.gpus = {gpuA, gpuB};
	CrossAdapterTransferSummary xfer;
	xfer.sourceAdapter = "0000:00:02.0";
	xfer.destAdapter = "0000:01:00.0";
	xfer.copyLatencyNs = 620000;
	xfer.throughputMbS = 746.5;
	xfer.droppedFrames = 2;
	xfer.transport = "D3D12-CrossAdapter";
	split.crossAdapterTransfer = xfer;

	check(split.HasSplitPipelineRoles(), "detects #6894 split roles across two GPUs");
	auto lines = BuildTooltipLines(split);
	check(has_line_containing(lines, "NVIDIA RTX 4080 [Composite] [Encode]"),
	      "active composite GPU shows split [Composite] [Encode] badges");
	check(has_line_containing(lines, "Intel UHD 770 — 24% [Capture]"), "capture GPU shows [Capture] badge");
	check(has_line_containing(lines, "PCIe Offload (D3D12-CrossAdapter): 0.62 ms · 746.5 MB/s · 2 dropped"),
	      "tooltip renders live cross-adapter offload latency, throughput, and drops");

	// Offload saturation advisory renders when GPU A >95% and offload is inactive
	ReportModel sat;
	sat.capabilities.crossAdapterTransfer = true;
	sat.gpus = {gpuA, gpuB};
	sat.offloadSaturationAdvisory = true;
	auto satLines = BuildTooltipLines(sat);
	check(has_line_containing(satLines, "Primary GPU is saturated (>95%)"),
	      "tooltip shows offload saturation advisory when GPU A >95% and secondary GPU is idle");

	// Dialog visibility plan for split-GPU card, controls, and saturation banner
	auto splitPlan = ComputeDialogPlan(split);
	check(splitPlan.showSplitGpuCard, "active split-GPU transfer shows Split-GPU card");
	check(splitPlan.showSplitGpuControls, "multi-GPU offload-capable host shows Split-GPU controls");
	check(!splitPlan.showOffloadSaturationBanner, "saturation banner hidden while offload is active");

	auto satPlan = ComputeDialogPlan(sat);
	check(satPlan.showOffloadSaturationBanner, "saturation banner shown when GPU A >95% and offload inactive");
	check(satPlan.showSplitGpuCard && satPlan.showSplitGpuControls,
	      "multi-GPU idle offload host shows Split-GPU card & controls");

	// Single-GPU / macOS UMA hides Split-GPU card and controls (zero clutter)
	ReportModel singleGpu;
	singleGpu.gpus = {gpuB};
	auto singlePlan = ComputeDialogPlan(singleGpu);
	check(!singlePlan.showSplitGpuCard && !singlePlan.showSplitGpuControls,
	      "single-GPU / UMA hides Split-GPU card and controls");

	// Route formatting, secondary candidates, and hex LUID parsing
	gpuA.id = "0000:00:02.0";
	gpuB.id = "0000:01:00.0";
	split.gpus = {gpuA, gpuB};
	const std::string route = FormatOffloadRouteLabel(split, xfer, Strings());
	check(route.find("Intel UHD 770") != std::string::npos && route.find("NVIDIA RTX 4080") != std::string::npos,
	      "FormatOffloadRouteLabel resolves human-readable GPU names");
	check(FormatLatencyMs(620000) == "0.62 ms", "FormatLatencyMs formats nanoseconds to ms");
	check(FormatThroughputMbS(746.5) == "746.5 MB/s", "FormatThroughputMbS formats MB/s");
	check(SecondaryGpuCandidates(split).size() == 1, "SecondaryGpuCandidates excludes active composite GPU");
	check(ParseHexLuid("0x1a2b3c4d").value_or(0) == 0x1a2b3c4dULL, "ParseHexLuid parses 0x hex LUID");
	check(ParseHexLuid("luid:0x1002").value_or(0) == 0x1002ULL, "ParseHexLuid parses luid:0x prefix");
	check(!ParseHexLuid("/dev/dri/renderD129").has_value(), "ParseHexLuid rejects Linux DRM node paths");

	// Timer gating delegates cleanly to GpuStatusTimerPolicy (#6578)
	check(DialogRefreshIntervalMs(true, false) == 0, "hidden/minimized dialog stops 1 Hz timer");
	check(DialogRefreshIntervalMs(true, true) == GpuStatusTimerPolicy::kSampleIntervalMs,
	      "shown dialog refreshes at 1 Hz");
}

/* OBS renders on the CPU, so no GPU has a role: the tooltip says so and marks
 * no GPU as the one in use (#8332). */
static void test_no_gpu_in_use()
{
	using namespace GpuStatusViewModel;
	ReportModel model;
	model.summary = "Rendering on the CPU";
	for (const char *name : {"First GPU", "Second GPU"}) {
		AdapterSnapshot gpu;
		gpu.index = static_cast<int>(model.gpus.size());
		gpu.name = name;
		gpu.utilization = 22;
		model.gpus.push_back(gpu);
	}
	const auto lines = BuildTooltipLines(model);
	check(!lines.empty() && lines[0] == model.summary, "the tooltip starts with the summary");
	bool listed = false;
	bool marked = false;
	for (const auto &line : lines) {
		listed = listed || line.find("First GPU") != std::string::npos;
		marked = marked || line.find("★") != std::string::npos;
	}
	check(listed, "the GPUs are still listed");
	check(!marked, "no GPU is marked as the one in use");
}

int main()
{
	test_windows_full_pdh_capability_gating();
	test_linux_amd_fdinfo_and_flatpak_sandboxed();
	test_macos_apple_silicon_excludes_media_engine();
	test_6894_split_pipeline_roles_badges();
	test_no_gpu_in_use();

	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_gpu_status_view_model: ok");
	return 0;
}
