#pragma once

#include "GpuStatusTimerPolicy.hpp"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <iomanip>
#include <optional>
#include <sstream>
#include <string>
#include <vector>

/* Pure, Qt-free, OS-agnostic view-model and capability-gating policy for the
 * Multi-GPU status bar tooltip and non-modal OBSGpuStatusDialog (#6901 / #6893).
 *
 * Zero platform #ifdef branches live here or in the Qt frontend: every section,
 * engine row, scope notice, and multi-GPU badge is derived strictly from
 * runtime GpuCapabilities and GpuAdapterSnapshot values supplied by
 * rust/obs-gpu-status. */
namespace GpuStatusViewModel {

struct EngineCapabilities {
	bool render3d = false;
	bool compute = false;
	bool videoEncode = false;
	bool videoDecode = false;
	bool videoUnified = false;
	bool copy = false;
	bool tiler = false;

	bool Any() const { return render3d || compute || videoEncode || videoDecode || videoUnified || copy || tiler; }
};

struct Capabilities {
	bool multiGpuEnumeration = false;
	bool wholeGpuUtilization = false;
	bool perProcessUtilization = false;
	bool topExternalProcesses = false;
	EngineCapabilities engines;
	bool vramUsage = false;
	bool vramBudget = false;
	bool idleDgpuDetection = false;
	bool gpuPassTimers = false;
	bool crossAdapterTransfer = false;
	std::string scope = "unavailable";
};

struct PipelineRoles {
	bool capture = false;
	bool composite = false;
	bool encode = false;

	bool Any() const { return capture || composite || encode; }
	bool AllOnOne() const { return capture && composite && encode; }
};

struct EngineValues {
	std::optional<int> render3d;
	std::optional<int> compute;
	std::optional<int> videoEncode;
	std::optional<int> videoDecode;
	std::optional<int> videoUnified;
	std::optional<int> copy;
	std::optional<int> tiler;
};

struct VramMetrics {
	std::optional<uint64_t> usedBytes;
	std::optional<uint64_t> totalBytes;
	std::optional<uint64_t> obsUsedBytes;
	std::optional<uint64_t> obsBudgetBytes;
};

struct ProcessUsage {
	uint32_t pid = 0;
	std::string name;
	std::optional<int> percent;
	std::optional<uint64_t> vramBytes;
	bool isSelf = false;
};

struct AdapterSnapshot {
	int index = 0;
	std::string id;
	std::string name;
	std::string vendor;
	std::string role; // "integrated", "discrete", "virtual", "unknown"
	PipelineRoles roles;
	std::optional<int> utilization;
	std::optional<int> obsUtilization;
	EngineValues engines;
	std::optional<VramMetrics> vram;
	std::vector<ProcessUsage> topProcesses;
	std::string backendTag;
};

struct CrossAdapterTransferSummary {
	std::string sourceAdapter;
	std::string destAdapter;
	uint64_t copyLatencyNs = 0;
	double throughputMbS = 0.0;
	uint64_t droppedFrames = 0;
	std::string transport;
};

struct ReportModel {
	std::string adapter;
	std::string summary;
	std::vector<std::string> details;
	std::vector<std::string> causes;
	std::vector<std::string> logLines;
	Capabilities capabilities;
	std::vector<AdapterSnapshot> gpus;
	bool idleDgpuAdvisory = false;
	bool offloadSaturationAdvisory = false;
	std::optional<CrossAdapterTransferSummary> crossAdapterTransfer;

	const AdapterSnapshot *ActiveGpu() const
	{
		for (const auto &g : gpus) {
			if (g.roles.composite) {
				return &g;
			}
		}
		for (const auto &g : gpus) {
			if (g.roles.Any()) {
				return &g;
			}
		}
		return gpus.empty() ? nullptr : &gpus.front();
	}

	bool HasSplitPipelineRoles() const
	{
		int roleAdapters = 0;
		for (const auto &g : gpus) {
			if (g.roles.Any()) {
				roleAdapters++;
			}
		}
		return roleAdapters > 1;
	}
};

struct Strings {
	std::string badgeObs = "OBS";
	std::string badgeObsActive = "OBS Active";
	std::string badgeCapture = "Capture";
	std::string badgeComposite = "Composite";
	std::string badgeEncode = "Encode";
	std::string roleIntegrated = "iGPU";
	std::string roleDiscrete = "dGPU";
	std::string engine3d = "3D";
	std::string engineRenderer = "Renderer";
	std::string engineTiler = "Tiler";
	std::string engineCompute = "Compute";
	std::string engineVideoEncode = "Video Encode";
	std::string engineVideoDecode = "Video Decode";
	std::string engineVideoUnified = "Video (Enc/Dec)";
	std::string engineCopy = "Copy";
	std::string scopeSameUser = "Same-user processes only";
	std::string scopeSandboxed = "OBS only (sandboxed)";
	std::string scopeExcludesMediaEngine = "GPU (3D/Compute; excludes Media Engine)";
	std::string scopeUnavailable = "GPU telemetry unavailable";
	std::string idleDgpuTooltip = "Advisory: OBS is running on the integrated GPU while a discrete GPU is idle.";
	std::string offloadSaturationTooltip =
		"Advisory: Primary GPU is saturated (>95%) while a secondary GPU is idle; consider GPU-split offload.";
	std::string vramBudgetHigh = "VRAM budget pressure";
	std::string tooltipFooter = "Click for breakdown & live GPU flame graph";
	std::string totalPrefix = "Total";
	std::string wholeGpuPrefix = "Whole GPU";
	std::string obsPrefix = "OBS";
	std::string otherPrefix = "Other";
	std::string vramPrefix = "VRAM";
};

struct EngineDisplayItem {
	std::string label;
	int percent = 0;
};

struct DialogVisibilityPlan {
	bool showIdleDgpuBanner = false;
	bool showSystemGpusCard = false;
	bool showEnginesCard = false;
	bool showTopConsumersCard = false;
	bool showTopProcessRows = false;
	bool showScopeNotice = false;
	bool showCausesSection = false;
	bool showLogSection = false;
};

inline std::string FormatBytes(uint64_t bytes)
{
	constexpr double kGiB = 1024.0 * 1024.0 * 1024.0;
	char buf[48];
	if (bytes >= static_cast<uint64_t>(1024ULL * 1024ULL * 1024ULL)) {
		std::snprintf(buf, sizeof(buf), "%.1f GB", static_cast<double>(bytes) / kGiB);
		return std::string(buf);
	}
	if (bytes >= static_cast<uint64_t>(1024ULL * 1024ULL)) {
		std::snprintf(buf, sizeof(buf), "%llu MB",
			      static_cast<unsigned long long>((bytes + 524288ULL) / 1048576ULL));
		return std::string(buf);
	}
	if (bytes >= 1024ULL) {
		std::snprintf(buf, sizeof(buf), "%llu KB", static_cast<unsigned long long>(bytes / 1024ULL));
		return std::string(buf);
	}
	std::snprintf(buf, sizeof(buf), "%llu B", static_cast<unsigned long long>(bytes));
	return std::string(buf);
}

inline std::string RolePill(const std::string &role, const Strings &s)
{
	if (role == "integrated") {
		return s.roleIntegrated;
	}
	if (role == "discrete") {
		return s.roleDiscrete;
	}
	return "";
}

inline std::vector<std::string> FormatRoleBadges(const PipelineRoles &roles, bool splitRoles, bool verboseSingle,
						 const Strings &s)
{
	std::vector<std::string> out;
	if (!roles.Any()) {
		return out;
	}
	if (!splitRoles && roles.AllOnOne()) {
		out.push_back(verboseSingle ? s.badgeObsActive : s.badgeObs);
		return out;
	}
	if (roles.capture) {
		out.push_back(s.badgeCapture);
	}
	if (roles.composite) {
		out.push_back(s.badgeComposite);
	}
	if (roles.encode) {
		out.push_back(s.badgeEncode);
	}
	return out;
}

inline std::string ScopeNotice(const std::string &scope, const Strings &s)
{
	if (scope == "full_system" || scope.empty()) {
		return "";
	}
	if (scope == "same_user") {
		return s.scopeSameUser;
	}
	if (scope == "self_only_sandboxed") {
		return s.scopeSandboxed;
	}
	if (scope == "excludes_media_engine") {
		return s.scopeExcludesMediaEngine;
	}
	if (scope == "unavailable") {
		return s.scopeUnavailable;
	}
	return "";
}

inline std::vector<EngineDisplayItem> BuildEngineItems(const AdapterSnapshot &gpu, const Capabilities &caps,
						       const Strings &s)
{
	std::vector<EngineDisplayItem> items;
	const auto push = [&](bool supported, const std::optional<int> &val, const std::string &label) {
		if (supported && val.has_value()) {
			items.push_back(EngineDisplayItem{label, std::clamp(*val, 0, 100)});
		}
	};

	const std::string &primary3dLabel = caps.engines.tiler ? s.engineRenderer : s.engine3d;
	push(caps.engines.render3d, gpu.engines.render3d, primary3dLabel);
	push(caps.engines.tiler, gpu.engines.tiler, s.engineTiler);
	push(caps.engines.compute, gpu.engines.compute, s.engineCompute);
	push(caps.engines.videoEncode, gpu.engines.videoEncode, s.engineVideoEncode);
	push(caps.engines.videoDecode, gpu.engines.videoDecode, s.engineVideoDecode);
	push(caps.engines.videoUnified, gpu.engines.videoUnified, s.engineVideoUnified);
	push(caps.engines.copy, gpu.engines.copy, s.engineCopy);
	return items;
}

inline std::optional<int> VramBudgetPercent(const VramMetrics &vram, const Capabilities &caps)
{
	const auto used = vram.obsUsedBytes;
	const auto budget = vram.obsBudgetBytes;
	if (!caps.vramBudget || !used.has_value() || !budget.has_value() || *budget == 0) {
		return std::nullopt;
	}
	const double pct = (static_cast<double>(*used) * 100.0) / static_cast<double>(*budget);
	return std::clamp(static_cast<int>(std::lround(pct)), 0, 999);
}

inline std::optional<std::string> FormatVramSummaryLine(const VramMetrics &v, const Capabilities &caps,
							const Strings &s, bool includeBudgetWarning)
{
	const auto used = v.usedBytes;
	const auto total = v.totalBytes;
	const auto obsUsed = v.obsUsedBytes;
	if (!caps.vramUsage || (!used.has_value() && !obsUsed.has_value())) {
		return std::nullopt;
	}

	std::string line = s.vramPrefix + ": ";
	if (used.has_value() && total.has_value() && *total > 0) {
		line += FormatBytes(*used) + " / " + FormatBytes(*total);
	} else if (used.has_value()) {
		line += FormatBytes(*used);
	} else if (obsUsed.has_value()) {
		line += FormatBytes(*obsUsed);
	}
	if (obsUsed.has_value() && used.has_value()) {
		line += " (" + s.obsPrefix + ": " + FormatBytes(*obsUsed) + ")";
	}
	if (includeBudgetWarning) {
		if (const auto budgetPct = VramBudgetPercent(v, caps); budgetPct.has_value() && *budgetPct >= 85) {
			line += " — " + s.vramBudgetHigh + " (" + std::to_string(*budgetPct) + "%)";
		}
	}
	return line;
}

inline std::string JoinStrings(const std::vector<std::string> &items, const std::string &sep)
{
	std::ostringstream oss;
	for (size_t i = 0; i < items.size(); ++i) {
		if (i > 0) {
			oss << sep;
		}
		oss << items[i];
	}
	return oss.str();
}

inline void AppendActiveGpuHeaderAndLoad(const AdapterSnapshot &active, const ReportModel &model, bool splitRoles,
					 const std::string &scopeNote, const Strings &s,
					 std::vector<std::string> &lines)
{
	std::string header = active.name.empty() ? model.adapter : active.name;
	for (const auto &b : FormatRoleBadges(active.roles, splitRoles, false, s)) {
		header += " [" + b + "]";
	}
	if (!header.empty()) {
		lines.push_back(std::move(header));
	}

	const auto util = active.utilization;
	const auto obsUtil = active.obsUtilization;
	if (!util.has_value()) {
		if (!scopeNote.empty()) {
			lines.push_back(scopeNote);
		}
		return;
	}

	const int total = std::clamp(*util, 0, 100);
	if (model.capabilities.perProcessUtilization && obsUtil.has_value()) {
		const int obs = std::clamp(*obsUtil, 0, total);
		const int other = std::max(0, total - obs);
		lines.push_back(s.totalPrefix + ": " + std::to_string(total) + "% (" + s.obsPrefix + ": " +
				std::to_string(obs) + "% · " + s.otherPrefix + ": " + std::to_string(other) + "%)");
		return;
	}

	std::string line = s.wholeGpuPrefix + ": " + std::to_string(total) + "%";
	if (!scopeNote.empty()) {
		line += " (" + scopeNote + ")";
	}
	lines.push_back(std::move(line));
}

inline void AppendActiveGpuDetails(const AdapterSnapshot &active, const ReportModel &model,
				   const std::string &scopeNote, const Strings &s, std::vector<std::string> &lines)
{
	if (const auto engines = BuildEngineItems(active, model.capabilities, s); !engines.empty()) {
		std::vector<std::string> parts;
		parts.reserve(engines.size());
		for (const auto &e : engines) {
			parts.push_back(e.label + ": " + std::to_string(e.percent) + "%");
		}
		lines.push_back(JoinStrings(parts, " · "));
	}

	if (const auto &vram = active.vram; vram.has_value()) {
		if (auto vramLine = FormatVramSummaryLine(*vram, model.capabilities, s, true); vramLine.has_value()) {
			lines.push_back(std::move(*vramLine));
		}
	}

	// Scope note when per-process utilization was shown but scope still carries a caveat
	// (e.g., macOS ExcludesMediaEngine or Linux SameUser).
	if (!scopeNote.empty() && model.capabilities.perProcessUtilization && active.utilization.has_value() &&
	    active.obsUtilization.has_value()) {
		lines.push_back(scopeNote);
	}
}

inline void AppendCrossAdapterSummaryLine(const ReportModel &model, const Strings &s, std::vector<std::string> &lines)
{
	if (const auto &xfer = model.crossAdapterTransfer; xfer.has_value()) {
		std::ostringstream oss;
		oss << std::fixed << std::setprecision(2);
		oss << "PCIe Offload (" << (xfer->transport.empty() ? "async" : xfer->transport)
		    << "): " << (static_cast<double>(xfer->copyLatencyNs) / 1e6) << " ms · " << std::setprecision(1)
		    << xfer->throughputMbS << " MB/s";
		if (xfer->droppedFrames > 0) {
			oss << " · " << xfer->droppedFrames << " dropped";
		}
		lines.push_back(oss.str());
	} else if (model.offloadSaturationAdvisory && !s.offloadSaturationTooltip.empty()) {
		lines.push_back(s.offloadSaturationTooltip);
	}
}

inline void AppendMultiGpuMiniList(const ReportModel &model, const AdapterSnapshot *active, bool splitRoles,
				   const Strings &s, std::vector<std::string> &lines)
{
	if (model.gpus.size() < 2) {
		return;
	}
	for (const auto &g : model.gpus) {
		const bool isActive = (&g == active) || g.roles.Any();
		std::string row = isActive ? "★ " : "  ";
		if (const std::string pill = RolePill(g.role, s); !pill.empty()) {
			row += "[" + pill + "] ";
		}
		row += g.name;
		if (const auto util = g.utilization; util.has_value()) {
			row += " — " + std::to_string(std::clamp(*util, 0, 100)) + "%";
		}
		if (splitRoles) {
			for (const auto &b : FormatRoleBadges(g.roles, true, false, s)) {
				row += " [" + b + "]";
			}
		}
		lines.push_back(std::move(row));
	}
	if (model.idleDgpuAdvisory) {
		lines.push_back(s.idleDgpuTooltip);
	}
	AppendCrossAdapterSummaryLine(model, s, lines);
}

inline std::vector<std::string> BuildTooltipLines(const ReportModel &model, const Strings &s = Strings())
{
	std::vector<std::string> lines;
	const AdapterSnapshot *active = model.ActiveGpu();
	const bool splitRoles = model.HasSplitPipelineRoles();
	const std::string scopeNote = ScopeNotice(model.capabilities.scope, s);

	if (active != nullptr) {
		AppendActiveGpuHeaderAndLoad(*active, model, splitRoles, scopeNote, s, lines);
		AppendActiveGpuDetails(*active, model, scopeNote, s, lines);
	} else if (!model.summary.empty()) {
		lines.push_back(model.summary);
	}

	AppendMultiGpuMiniList(model, active, splitRoles, s, lines);

	for (const auto &d : model.details) {
		if (!d.empty()) {
			lines.push_back(d);
		}
	}

	if (!s.tooltipFooter.empty()) {
		lines.push_back(s.tooltipFooter);
	}
	return lines;
}

inline DialogVisibilityPlan ComputeDialogPlan(const ReportModel &model, const Strings &s = Strings())
{
	DialogVisibilityPlan plan;
	plan.showIdleDgpuBanner = model.idleDgpuAdvisory;
	plan.showSystemGpusCard = !model.gpus.empty();

	const AdapterSnapshot *active = model.ActiveGpu();
	if (active != nullptr) {
		plan.showEnginesCard = !BuildEngineItems(*active, model.capabilities, s).empty();
	}

	const std::string scopeNote = ScopeNotice(model.capabilities.scope, s);
	plan.showTopProcessRows = model.capabilities.topExternalProcesses && active != nullptr &&
				  !active->topProcesses.empty();
	plan.showScopeNotice = !scopeNote.empty();
	plan.showTopConsumersCard = plan.showTopProcessRows || plan.showScopeNotice;

	plan.showCausesSection = !model.causes.empty();
	plan.showLogSection = !model.logLines.empty();
	return plan;
}

inline int DialogRefreshIntervalMs(bool available, bool shown)
{
	return GpuStatusTimerPolicy::IntervalMs(available, shown);
}

} // namespace GpuStatusViewModel
