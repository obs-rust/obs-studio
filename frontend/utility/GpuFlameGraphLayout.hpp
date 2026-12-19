#pragma once

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <optional>
#include <string>
#include <vector>

/* Pure, Qt-free activation policy and icicle layout/hit-testing/zoom engine
 * for GpuFlameGraphWidget (#6902 / #6893, coordinated with #6894).
 *
 * Zero platform #ifdef branches live here or in GpuFlameGraphWidget. */
namespace GpuFlameGraphLayout {

inline constexpr int kLivePollIntervalMs = 100;

/* Live GPU pass timing activates strictly iff the collapsible section is
 * expanded, the dialog is actually shown (showEvent/hideEvent, never
 * isVisible()), the user has not paused capture, and the graphics backend
 * supports non-blocking GPU pass timers. */
inline constexpr bool ShouldActivateLiveProfiler(bool expanded, bool shown, bool paused, bool gpuPassTimersSupported)
{
	return expanded && shown && !paused && gpuPassTimersSupported;
}

inline constexpr int PollIntervalMs(bool liveActive)
{
	return liveActive ? kLivePollIntervalMs : 0;
}

struct PassNode {
	std::string name;
	std::string plugin;
	std::string kind; // "canvas_composite", "scene", "source", "filter", etc.
	std::string lane = "graphics_render";
	std::string adapterId;
	uint64_t totalNs = 0;
	uint64_t selfNs = 0;
	uint64_t emaTotalNs = 0;
	uint64_t emaSelfNs = 0;
	uint64_t gpuMemoryBytes = 0;
	uint64_t gpuResources = 0;
	std::vector<PassNode> children;
};

struct EncodeSpan {
	std::string name;
	std::string plugin;
	std::string adapterId;
	std::string lane = "hardware_encode";
	uint64_t frameNs = 0;
	uint64_t emaNs = 0;
	uint64_t maxNs = 0;
	uint64_t calls = 0;
};

struct CrossAdapterTransfer {
	std::string sourceAdapterId;
	std::string destAdapterId;
	uint64_t copyLatencyNs = 0;
	double throughputMbS = 0.0;
	uint64_t droppedOffloads = 0;
	std::string transport;
};

struct FlameSnapshot {
	bool active = false;
	uint64_t consumers = 0;
	uint64_t frameIndex = 0;
	uint64_t skippedFrames = 0;
	uint64_t frameBudgetNs = 16666667;
	uint64_t totalGpuNs = 0;
	uint64_t emaTotalGpuNs = 0;
	std::string adapterId;
	std::vector<PassNode> passes;
	std::vector<EncodeSpan> encodeLane;
	std::optional<CrossAdapterTransfer> crossAdapterTransfer;
};

/* How the unzoomed graphics axis is scaled (#7272). FitWork spans OBS's own
 * GPU time so the breakdown is readable; FrameBudget spans the frame budget
 * so headroom is visible. */
enum class ScaleMode { FitWork, FrameBudget };

struct LayoutBar {
	int id = 0;
	int row = 0;
	double x = 0.0;
	double width = 0.0;
	std::string name;
	std::string plugin;
	std::string kind;
	std::string lane;
	std::string adapterId;
	uint64_t totalNs = 0;
	uint64_t selfNs = 0;
	uint64_t gpuMemoryBytes = 0;
	uint64_t gpuResources = 0;
	double budgetPercent = 0.0;
	std::vector<int> path;
	bool zoomable = false;
};

struct LayoutMetrics {
	double rowHeight = 22.0;
	double rowGap = 3.0;
	double topPadding = 24.0;
	double dividerHeight = 20.0;
};

struct LayoutResult {
	/* No pass has been timed yet: nothing to draw (#7272). */
	bool waiting = false;
	double timeScaleNs = 16666667.0;
	double budgetX = 0.0;
	int graphicsRows = 1;
	bool hasEncodeLane = false;
	bool hasTransferLane = false;
	std::vector<LayoutBar> graphicsBars;
	std::vector<LayoutBar> encodeBars;
	std::optional<LayoutBar> transferBar;

	double TotalHeight(const LayoutMetrics &m = LayoutMetrics()) const
	{
		double h = m.topPadding + static_cast<double>(std::max(1, graphicsRows)) * (m.rowHeight + m.rowGap);
		if (hasEncodeLane) {
			h += m.dividerHeight + m.rowHeight + m.rowGap;
		}
		if (hasTransferLane) {
			h += m.dividerHeight + m.rowHeight + m.rowGap;
		}
		return h + 8.0;
	}
};

/* An encoder that encoded nothing this frame and has no history (#7272). */
inline bool IsIdleEncoder(const EncodeSpan &enc)
{
	return enc.calls == 0 && enc.frameNs == 0 && enc.emaNs == 0;
}

inline uint64_t PickTotalNs(const PassNode &n, bool useEma)
{
	return useEma && n.emaTotalNs > 0 ? n.emaTotalNs : n.totalNs;
}

inline uint64_t PickSelfNs(const PassNode &n, bool useEma)
{
	return useEma && n.emaSelfNs > 0 ? n.emaSelfNs : n.selfNs;
}

inline const PassNode *ResolveZoomPath(const std::vector<PassNode> &roots, const std::vector<int> &zoomPath)
{
	if (zoomPath.empty()) {
		return nullptr;
	}
	const std::vector<PassNode> *level = &roots;
	const PassNode *current = nullptr;
	for (int idx : zoomPath) {
		if (idx < 0 || static_cast<size_t>(idx) >= level->size()) {
			return nullptr;
		}
		current = &(*level)[static_cast<size_t>(idx)];
		level = &current->children;
	}
	return current;
}

inline void AppendNodeRecursive(const PassNode &node, int row, double startX, double scalePxPerNs, uint64_t budgetNs,
				bool useEma, const std::vector<int> &path, int &nextId, int &maxRow,
				std::vector<LayoutBar> &out)
{
	const uint64_t totalNs = PickTotalNs(node, useEma);
	const uint64_t selfNs = PickSelfNs(node, useEma);
	const double width = static_cast<double>(totalNs) * scalePxPerNs;
	if (width < 0.5) {
		return;
	}
	maxRow = std::max(maxRow, row);

	LayoutBar bar;
	bar.id = nextId++;
	bar.row = row;
	bar.x = startX;
	bar.width = width;
	bar.name = node.name;
	bar.plugin = node.plugin;
	bar.kind = node.kind;
	bar.lane = node.lane;
	bar.adapterId = node.adapterId;
	bar.totalNs = totalNs;
	bar.selfNs = selfNs;
	bar.gpuMemoryBytes = node.gpuMemoryBytes;
	bar.gpuResources = node.gpuResources;
	bar.budgetPercent = budgetNs > 0 ? (static_cast<double>(totalNs) * 100.0) / static_cast<double>(budgetNs) : 0.0;
	bar.path = path;
	bar.zoomable = true;
	out.push_back(std::move(bar));

	double childX = startX;
	for (size_t i = 0; i < node.children.size(); ++i) {
		std::vector<int> childPath = path;
		childPath.push_back(static_cast<int>(i));
		const double childW = static_cast<double>(PickTotalNs(node.children[i], useEma)) * scalePxPerNs;
		AppendNodeRecursive(node.children[i], row + 1, childX, scalePxPerNs, budgetNs, useEma, childPath,
				    nextId, maxRow, out);
		childX += childW;
	}
}

inline uint64_t ComputeRootTotalNs(const FlameSnapshot &snap, const PassNode *zoomed, bool useEma)
{
	if (zoomed != nullptr) {
		return PickTotalNs(*zoomed, useEma);
	}
	uint64_t total = useEma && snap.emaTotalGpuNs > 0 ? snap.emaTotalGpuNs : snap.totalGpuNs;
	if (total == 0) {
		for (const auto &p : snap.passes) {
			total += PickTotalNs(p, useEma);
		}
	}
	return total;
}

inline void AppendUnzoomedRootAndStages(const FlameSnapshot &snap, uint64_t rootTotalNs, double pxPerNs,
					uint64_t budgetNs, bool useEma, bool showBudget,
					std::optional<double> externalGpuPercent, int &nextId, int &maxRow,
					std::vector<LayoutBar> &outBars)
{
	const double obsWidth = static_cast<double>(rootTotalNs) * pxPerNs;
	LayoutBar obsRoot;
	obsRoot.id = nextId++;
	obsRoot.row = 0;
	obsRoot.x = 0.0;
	obsRoot.width = obsWidth;
	obsRoot.name = "OBS Graphics Render";
	obsRoot.kind = "frame_root";
	obsRoot.lane = "graphics_render";
	obsRoot.adapterId = snap.adapterId;
	obsRoot.totalNs = rootTotalNs;
	obsRoot.selfNs = rootTotalNs;
	obsRoot.budgetPercent = (static_cast<double>(rootTotalNs) * 100.0) / static_cast<double>(budgetNs);
	outBars.push_back(std::move(obsRoot));

	double cursor = obsWidth;
	const double budgetPx = static_cast<double>(budgetNs) * pxPerNs;
	if (showBudget && externalGpuPercent.has_value() && *externalGpuPercent > 0.5 && cursor < budgetPx) {
		const double extPct = std::clamp(*externalGpuPercent, 0.0, 100.0);
		const double extWidth = std::min(budgetPx - cursor, (extPct / 100.0) * budgetPx);
		if (extWidth >= 1.0) {
			LayoutBar extBar;
			extBar.id = nextId++;
			extBar.row = 0;
			extBar.x = cursor;
			extBar.width = extWidth;
			extBar.name = "Other Apps / Contention";
			extBar.kind = "external_gpu";
			extBar.lane = "graphics_render";
			extBar.adapterId = snap.adapterId;
			extBar.totalNs = static_cast<uint64_t>(extWidth / pxPerNs);
			extBar.selfNs = extBar.totalNs;
			extBar.budgetPercent = extPct;
			outBars.push_back(std::move(extBar));
			cursor += extWidth;
		}
	}
	if (showBudget && cursor + 1.0 < budgetPx) {
		LayoutBar idleBar;
		idleBar.id = nextId++;
		idleBar.row = 0;
		idleBar.x = cursor;
		idleBar.width = budgetPx - cursor;
		idleBar.name = "Unused frame budget";
		idleBar.kind = "idle";
		idleBar.lane = "graphics_render";
		idleBar.adapterId = snap.adapterId;
		idleBar.totalNs = static_cast<uint64_t>((budgetPx - cursor) / pxPerNs);
		idleBar.selfNs = idleBar.totalNs;
		idleBar.budgetPercent = (static_cast<double>(idleBar.totalNs) * 100.0) / static_cast<double>(budgetNs);
		outBars.push_back(std::move(idleBar));
	}

	double stageX = 0.0;
	for (size_t i = 0; i < snap.passes.size(); ++i) {
		std::vector<int> path = {static_cast<int>(i)};
		const double stageW = static_cast<double>(PickTotalNs(snap.passes[i], useEma)) * pxPerNs;
		AppendNodeRecursive(snap.passes[i], 1, stageX, pxPerNs, budgetNs, useEma, path, nextId, maxRow,
				    outBars);
		stageX += stageW;
	}
}

inline void PopulateEncodeLane(const FlameSnapshot &snap, double canvasWidthPx, double pxPerNs, uint64_t budgetNs,
			       bool useEma, int &nextId, LayoutResult &res)
{
	double encX = 0.0;
	for (const auto &enc : snap.encodeLane) {
		if (IsIdleEncoder(enc)) {
			continue;
		}
		res.hasEncodeLane = true;
		const uint64_t ns = useEma && enc.emaNs > 0 ? enc.emaNs : enc.frameNs;
		const double w = std::max(2.0, static_cast<double>(ns) * pxPerNs);
		LayoutBar bar;
		bar.id = nextId++;
		bar.row = 0;
		bar.x = encX;
		bar.width = std::min(w, std::max(0.0, canvasWidthPx - encX));
		bar.name = enc.name;
		bar.plugin = enc.plugin;
		bar.kind = "hardware_encode";
		bar.lane = "hardware_encode";
		bar.adapterId = enc.adapterId;
		bar.totalNs = ns;
		bar.selfNs = ns;
		bar.budgetPercent = (static_cast<double>(ns) * 100.0) / static_cast<double>(budgetNs);
		res.encodeBars.push_back(std::move(bar));
		encX += w + 2.0;
	}
}

inline void PopulateTransferLane(const FlameSnapshot &snap, double canvasWidthPx, double pxPerNs, uint64_t budgetNs,
				 int &nextId, LayoutResult &res)
{
	if (!snap.crossAdapterTransfer.has_value()) {
		return;
	}
	res.hasTransferLane = true;
	const auto &xfer = *snap.crossAdapterTransfer;
	LayoutBar bar;
	bar.id = nextId++;
	bar.row = 0;
	bar.x = 0.0;
	bar.width = std::clamp(static_cast<double>(xfer.copyLatencyNs) * pxPerNs, 4.0, canvasWidthPx);
	char labelBuf[256];
	std::snprintf(labelBuf, sizeof(labelBuf), "%s (%s -> %s, %.1f MB/s%s)", xfer.transport.c_str(),
		      xfer.sourceAdapterId.c_str(), xfer.destAdapterId.c_str(), xfer.throughputMbS,
		      xfer.droppedOffloads > 0 ? ", drops" : "");
	bar.name = labelBuf;
	bar.kind = "cross_adapter_transfer";
	bar.lane = "cross_adapter_transfer";
	bar.adapterId = xfer.sourceAdapterId + " -> " + xfer.destAdapterId;
	bar.totalNs = xfer.copyLatencyNs;
	bar.selfNs = xfer.copyLatencyNs;
	bar.budgetPercent = (static_cast<double>(xfer.copyLatencyNs) * 100.0) / static_cast<double>(budgetNs);
	res.transferBar = std::move(bar);
}

struct TopPassRow {
	std::string name;
	std::string kind;
	std::string parent;
	uint64_t selfNs = 0;
	uint64_t totalNs = 0;
	double sharePercent = 0.0; // self time as a share of OBS GPU time
};

/* The passes that cost the most self time, most expensive first (#7272). */
inline void CollectPassRows(const std::vector<PassNode> &nodes, const std::string &parent, bool useEma,
			    std::vector<TopPassRow> &out)
{
	for (const auto &node : nodes) {
		TopPassRow row;
		row.name = node.name;
		row.kind = node.kind;
		row.parent = parent;
		row.selfNs = PickSelfNs(node, useEma);
		row.totalNs = PickTotalNs(node, useEma);
		out.push_back(std::move(row));
		CollectPassRows(node.children, node.name, useEma, out);
	}
}

inline std::vector<TopPassRow> TopPasses(const FlameSnapshot &snap, bool useEma, size_t limit)
{
	std::vector<TopPassRow> rows;
	CollectPassRows(snap.passes, std::string(), useEma, rows);
	std::stable_sort(rows.begin(), rows.end(),
			 [](const TopPassRow &a, const TopPassRow &b) { return a.selfNs > b.selfNs; });
	if (rows.size() > limit) {
		rows.resize(limit);
	}
	const uint64_t obsNs = ComputeRootTotalNs(snap, nullptr, useEma);
	for (auto &row : rows) {
		row.sharePercent = obsNs > 0 ? static_cast<double>(row.selfNs) * 100.0 / static_cast<double>(obsNs)
					     : 0.0;
	}
	return rows;
}

/* One-line summary: OBS GPU time against the frame budget (#7272). */
inline std::string FormatHeadline(const FlameSnapshot &snap, bool useEma)
{
	if (snap.passes.empty()) {
		return "Waiting for the first GPU frame…";
	}
	const uint64_t budgetNs = snap.frameBudgetNs > 0 ? snap.frameBudgetNs : 16666667ULL;
	const uint64_t obsNs = ComputeRootTotalNs(snap, nullptr, useEma);
	const double obsMs = static_cast<double>(obsNs) / 1000000.0;
	const double budgetMs = static_cast<double>(budgetNs) / 1000000.0;
	const double share = static_cast<double>(obsNs) * 100.0 / static_cast<double>(budgetNs);
	char buf[160];
	std::snprintf(buf, sizeof(buf), "OBS GPU %.2f ms per frame · %.1f%% of the %.1f ms frame budget", obsMs, share,
		      budgetMs);
	return std::string(buf);
}

inline LayoutResult ComputeLayout(const FlameSnapshot &snap, double canvasWidthPx, bool useEma,
				  const std::vector<int> &zoomPath = {},
				  std::optional<double> externalGpuPercent = std::nullopt,
				  ScaleMode scaleMode = ScaleMode::FitWork)
{
	LayoutResult res;
	if (canvasWidthPx <= 1.0) {
		return res;
	}

	const uint64_t budgetNs = snap.frameBudgetNs > 0 ? snap.frameBudgetNs : 16666667ULL;
	const PassNode *zoomed = ResolveZoomPath(snap.passes, zoomPath);
	if (zoomed == nullptr && snap.passes.empty()) {
		res.waiting = true;
		res.budgetX = -1.0;
		return res;
	}
	const uint64_t rootTotalNs = ComputeRootTotalNs(snap, zoomed, useEma);
	const bool showBudget = zoomed == nullptr && scaleMode == ScaleMode::FrameBudget;

	const uint64_t axisNs = showBudget ? std::max(budgetNs, rootTotalNs) : std::max<uint64_t>(rootTotalNs, 1ULL);
	const double baseScaleNs = static_cast<double>(axisNs) * (zoomed != nullptr ? 1.0 : 1.08);
	res.timeScaleNs = baseScaleNs;
	const double pxPerNs = canvasWidthPx / baseScaleNs;
	const double budgetPx = static_cast<double>(budgetNs) * pxPerNs;
	res.budgetX = zoomed == nullptr && budgetPx <= canvasWidthPx ? budgetPx : -1.0;

	int nextId = 1;
	int maxRow = 0;

	if (zoomed != nullptr) {
		AppendNodeRecursive(*zoomed, 0, 0.0, pxPerNs, budgetNs, useEma, zoomPath, nextId, maxRow,
				    res.graphicsBars);
	} else {
		AppendUnzoomedRootAndStages(snap, rootTotalNs, pxPerNs, budgetNs, useEma, showBudget,
					    externalGpuPercent, nextId, maxRow, res.graphicsBars);
	}
	res.graphicsRows = maxRow + 1;

	PopulateEncodeLane(snap, canvasWidthPx, pxPerNs, budgetNs, useEma, nextId, res);
	PopulateTransferLane(snap, canvasWidthPx, pxPerNs, budgetNs, nextId, res);
	return res;
}

inline const LayoutBar *HitTestRowBars(const std::vector<LayoutBar> &bars, double x, int requiredRow)
{
	for (const auto &bar : bars) {
		if ((requiredRow < 0 || bar.row == requiredRow) && x >= bar.x && x <= bar.x + bar.width) {
			return &bar;
		}
	}
	return nullptr;
}

inline const LayoutBar *HitTest(const LayoutResult &layout, double x, double y,
				const LayoutMetrics &m = LayoutMetrics())
{
	if (y < m.topPadding) {
		return nullptr;
	}
	const double rowStep = m.rowHeight + m.rowGap;
	const double graphicsBottom = m.topPadding + static_cast<double>(std::max(1, layout.graphicsRows)) * rowStep;

	if (y < graphicsBottom) {
		const int row = static_cast<int>((y - m.topPadding) / rowStep);
		return HitTestRowBars(layout.graphicsBars, x, row);
	}

	double cursorY = graphicsBottom;
	if (layout.hasEncodeLane) {
		const double laneTop = cursorY + m.dividerHeight;
		if (y >= laneTop && y <= laneTop + m.rowHeight) {
			return HitTestRowBars(layout.encodeBars, x, -1);
		}
		cursorY = laneTop + rowStep;
	}

	if (layout.hasTransferLane && layout.transferBar.has_value()) {
		const double laneTop = cursorY + m.dividerHeight;
		const auto &bar = *layout.transferBar;
		if (y >= laneTop && y <= laneTop + m.rowHeight && x >= bar.x && x <= bar.x + bar.width) {
			return &bar;
		}
	}
	return nullptr;
}

inline std::string FormatHoverReadout(const LayoutBar &bar)
{
	const double totalMs = static_cast<double>(bar.totalNs) / 1000000.0;
	const double selfMs = static_cast<double>(bar.selfNs) / 1000000.0;
	char buf[320];
	std::snprintf(buf, sizeof(buf), "%s — Self: %.2f ms · Total: %.2f ms (%.1f%% budget)", bar.name.c_str(), selfMs,
		      totalMs, bar.budgetPercent);
	std::string out(buf);
	if (bar.gpuMemoryBytes > 0) {
		char memBuf[64];
		std::snprintf(memBuf, sizeof(memBuf), " · VRAM: %.1f MB (%llu res)",
			      static_cast<double>(bar.gpuMemoryBytes) / (1024.0 * 1024.0),
			      static_cast<unsigned long long>(bar.gpuResources));
		out += memBuf;
	}
	if (!bar.adapterId.empty()) {
		out += " · GPU: " + bar.adapterId;
	}
	return out;
}

} // namespace GpuFlameGraphLayout
