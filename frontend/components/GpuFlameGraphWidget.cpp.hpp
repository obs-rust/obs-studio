#include "frontend/build/frontend-gpu-status.pch.hpp"

namespace {

QString FlameTr(const char *key, const char *fallback)
{
	const char *text = nullptr;
	if (App() && App()->TranslateString(key, &text) && text && *text) {
		return QString::fromUtf8(text);
	}
	return QString::fromUtf8(fallback);
}

QColor ColorForBar(const GpuFlameGraphLayout::LayoutBar &bar)
{
	if (bar.kind == "frame_root") {
		return QColor(0x3a, 0x72, 0xb8);
	}
	if (bar.kind == "external_gpu") {
		return QColor(0x9e, 0x5c, 0x24);
	}
	if (bar.kind == "idle") {
		return QColor(0x3d, 0x44, 0x4d);
	}
	if (bar.kind == "canvas_composite") {
		return QColor(0x2d, 0x86, 0x59);
	}
	if (bar.kind == "output_scale") {
		return QColor(0x3f, 0x8c, 0x99);
	}
	if (bar.kind == "color_convert") {
		return QColor(0x5b, 0x7a, 0xa6);
	}
	if (bar.kind == "stage_readback") {
		return QColor(0x8c, 0x62, 0x39);
	}
	if (bar.kind == "gpu_encode_copy") {
		return QColor(0x7c, 0x52, 0x95);
	}
	if (bar.kind == "display_render") {
		return QColor(0x4c, 0x6b, 0x8a);
	}
	if (bar.kind == "scene") {
		return QColor(0x2e, 0x9e, 0x6b);
	}
	if (bar.kind == "source") {
		return QColor(0x4a, 0x90, 0xd9);
	}
	if (bar.kind == "filter") {
		return QColor(0xc4, 0x7a, 0x2c);
	}
	if (bar.kind == "hardware_encode") {
		return QColor(0x8e, 0x54, 0xa8);
	}
	if (bar.kind == "cross_adapter_transfer") {
		return QColor(0xc7, 0x4b, 0x50);
	}
	return QColor(0x55, 0x7a, 0x95);
}

GpuFlameGraphLayout::PassNode ParsePassNode(const QJsonObject &o)
{
	GpuFlameGraphLayout::PassNode n;
	n.name = o["name"].toString().toStdString();
	n.plugin = o["plugin"].toString().toStdString();
	n.kind = o["kind"].toString().toStdString();
	n.lane = o["lane"].toString("graphics_render").toStdString();
	if (o["adapter_id"].isString()) {
		n.adapterId = o["adapter_id"].toString().toStdString();
	}
	n.totalNs = static_cast<uint64_t>(std::max(0.0, o["total_ns"].toDouble(0.0)));
	n.selfNs = static_cast<uint64_t>(std::max(0.0, o["self_ns"].toDouble(0.0)));
	n.emaTotalNs = static_cast<uint64_t>(std::max(0.0, o["ema_total_ns"].toDouble(0.0)));
	n.emaSelfNs = static_cast<uint64_t>(std::max(0.0, o["ema_self_ns"].toDouble(0.0)));
	n.gpuMemoryBytes = static_cast<uint64_t>(std::max(0.0, o["gpu_memory_bytes"].toDouble(0.0)));
	n.gpuResources = static_cast<uint64_t>(std::max(0.0, o["gpu_resources"].toDouble(0.0)));
	const QJsonArray children = o["children"].toArray();
	for (const auto child : children) {
		n.children.push_back(ParsePassNode(child.toObject()));
	}
	return n;
}

GpuFlameGraphWidget::Backend DefaultLibobsBackend()
{
	GpuFlameGraphWidget::Backend b;
	b.acquire = []() -> int {
		proc_handler_t *ph = obs_get_proc_handler();
		if (!ph) {
			return 0;
		}
		calldata_t cd = {};
		int count = 0;
		if (proc_handler_call(ph, "source_profiler_live_gpu_acquire", &cd)) {
			count = static_cast<int>(calldata_int(&cd, "consumers"));
		}
		calldata_free(&cd);
		return count;
	};
	b.release = []() -> int {
		proc_handler_t *ph = obs_get_proc_handler();
		if (!ph) {
			return 0;
		}
		calldata_t cd = {};
		int count = 0;
		if (proc_handler_call(ph, "source_profiler_live_gpu_release", &cd)) {
			count = static_cast<int>(calldata_int(&cd, "consumers"));
		}
		calldata_free(&cd);
		return count;
	};
	b.fetchTreeJson = []() -> std::string {
		proc_handler_t *ph = obs_get_proc_handler();
		if (!ph) {
			return {};
		}
		calldata_t cd = {};
		std::string out;
		if (proc_handler_call(ph, "source_profiler_live_gpu_tree", &cd)) {
			const char *json = calldata_string(&cd, "json");
			if (json) {
				out = json;
			}
		}
		calldata_free(&cd);
		return out;
	};
	return b;
}

} // namespace

class GpuFlameGraphWidget::FlameCanvas : public QWidget {
public:
	explicit FlameCanvas(QWidget *parent = nullptr) : QWidget(parent)
	{
		setMouseTracking(true);
		setFixedHeight(targetHeight);
		setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Fixed);
	}

	QSize sizeHint() const override { return QSize(500, targetHeight); }
	QSize minimumSizeHint() const override { return QSize(200, targetHeight); }

	/* Returns whether the height changed. */
	bool SetData(const GpuFlameGraphLayout::LayoutResult *layoutPtr, uint64_t budgetNsIn, bool zoomedIn)
	{
		const int oldHeight = targetHeight;
		layout = layoutPtr;
		budgetNs = budgetNsIn;
		zoomed = zoomedIn;
		if (layout) {
			const int h = std::max(140, static_cast<int>(std::ceil(layout->TotalHeight(metrics))));
			if (targetHeight != h || minimumHeight() != h || maximumHeight() != h) {
				targetHeight = h;
				setFixedHeight(targetHeight);
				updateGeometry();
			}
		}
		update();
		return targetHeight != oldHeight;
	}

	std::function<void(const GpuFlameGraphLayout::LayoutBar *)> onHover;
	std::function<void(const std::vector<int> &)> onZoom;
	std::function<void()> onResetZoom;

protected:
	void paintEvent(QPaintEvent *) override
	{
		QPainter p(this);
		p.setRenderHint(QPainter::Antialiasing, false);
		p.fillRect(rect(), palette().color(QPalette::Base));

		if (!layout) {
			return;
		}

		const double w = static_cast<double>(width());
		const double rowStep = metrics.rowHeight + metrics.rowGap;

		if (layout->waiting) {
			p.setPen(palette().color(QPalette::PlaceholderText));
			p.drawText(rect(), Qt::AlignCenter,
				   FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.Waiting",
					   "Waiting for the first GPU frame…"));
			return;
		}

		// Time axis header
		p.setPen(palette().color(QPalette::PlaceholderText));
		const double scaleMs = layout->timeScaleNs / 1000000.0;
		p.drawText(QRectF(4.0, 2.0, 120.0, 18.0), Qt::AlignLeft | Qt::AlignVCenter, "0.0 ms");
		p.drawText(QRectF(w - 124.0, 2.0, 120.0, 18.0), Qt::AlignRight | Qt::AlignVCenter,
			   QString::number(scaleMs, 'f', scaleMs < 10.0 ? 2 : 1) + " ms");

		// Draw stacked graphics icicle bars
		for (const auto &bar : layout->graphicsBars) {
			const double y = metrics.topPadding + static_cast<double>(bar.row) * rowStep;
			DrawBar(p, bar, y);
		}

		double cursorY = metrics.topPadding + static_cast<double>(std::max(1, layout->graphicsRows)) * rowStep;

		// Parallel Hardware Encode lane
		if (layout->hasEncodeLane) {
			DrawDivider(p, cursorY,
				    FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.EncodeLane", "Hardware Encode"));
			const double laneY = cursorY + metrics.dividerHeight;
			for (const auto &bar : layout->encodeBars) {
				DrawBar(p, bar, laneY);
			}
			cursorY = laneY + rowStep;
		}

		// Conditional #6894 Cross-GPU Transfer (PCIe Offload) lane
		if (layout->hasTransferLane && layout->transferBar.has_value()) {
			DrawDivider(p, cursorY,
				    FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.TransferLane",
					    "Cross-GPU Transfer (PCIe Offload)"));
			const double laneY = cursorY + metrics.dividerHeight;
			DrawBar(p, *layout->transferBar, laneY);
		}

		// Dashed red Frame Budget marker
		if (!zoomed && layout->budgetX > 0.0 && layout->budgetX <= w) {
			QPen budgetPen(QColor(0xd9, 0x30, 0x25), 1.5, Qt::DashLine);
			p.setPen(budgetPen);
			p.drawLine(QPointF(layout->budgetX, 18.0), QPointF(layout->budgetX, height() - 2.0));

			const QString budgetLabel =
				QString::number(static_cast<double>(budgetNs) / 1000000.0, 'f', 1) + " ms";
			p.setPen(QColor(0xd9, 0x30, 0x25));
			const double labelRight = std::min(layout->budgetX - 4.0, w - 64.0);
			p.drawText(QRectF(std::max(4.0, labelRight - 86.0), 2.0, 86.0, 16.0),
				   Qt::AlignRight | Qt::AlignVCenter, budgetLabel);
		}
	}

	void mouseMoveEvent(QMouseEvent *event) override
	{
		if (!layout) {
			return;
		}
		const auto *hit =
			GpuFlameGraphLayout::HitTest(*layout, event->position().x(), event->position().y(), metrics);
		const int nextId = hit ? hit->id : -1;
		if (nextId != hoveredBarId) {
			hoveredBarId = nextId;
			update();
			if (onHover) {
				onHover(hit);
			}
		}
	}

	void leaveEvent(QEvent *event) override
	{
		QWidget::leaveEvent(event);
		if (hoveredBarId != -1) {
			hoveredBarId = -1;
			update();
			if (onHover) {
				onHover(nullptr);
			}
		}
	}

	void mousePressEvent(QMouseEvent *event) override
	{
		if (!layout) {
			return;
		}
		if (event->button() == Qt::RightButton) {
			if (onResetZoom) {
				onResetZoom();
			}
			return;
		}
		if (event->button() == Qt::LeftButton) {
			const auto *hit = GpuFlameGraphLayout::HitTest(*layout, event->position().x(),
								       event->position().y(), metrics);
			if (hit && hit->zoomable && !hit->path.empty() && onZoom) {
				onZoom(hit->path);
			}
		}
	}

	void resizeEvent(QResizeEvent *event) override
	{
		QWidget::resizeEvent(event);
		if (onResize) {
			onResize();
		}
	}

public:
	std::function<void()> onResize;

private:
	void DrawDivider(QPainter &p, double y, const QString &label)
	{
		p.setPen(palette().color(QPalette::Mid));
		p.drawLine(QPointF(0.0, y + 3.0), QPointF(width(), y + 3.0));
		p.setPen(palette().color(QPalette::Text));
		QFont f = font();
		f.setBold(true);
		p.setFont(f);
		p.drawText(QRectF(4.0, y + 4.0, width() - 8.0, metrics.dividerHeight - 4.0),
			   Qt::AlignLeft | Qt::AlignVCenter, label);
		p.setFont(font());
	}

	void DrawBar(QPainter &p, const GpuFlameGraphLayout::LayoutBar &bar, double y)
	{
		const QRectF r(bar.x, y, std::max(1.0, bar.width), metrics.rowHeight);
		QColor fill = ColorForBar(bar);
		if (bar.id == hoveredBarId) {
			fill = fill.lighter(120);
		}
		p.fillRect(r, fill);
		p.setPen(bar.id == hoveredBarId ? QColor(0xff, 0xff, 0xff) : fill.darker(140));
		p.drawRect(r);

		if (r.width() >= 28.0) {
			const QString text = QString::fromStdString(bar.name) + " (" +
					     QString::number(static_cast<double>(bar.totalNs) / 1000000.0, 'f', 2) +
					     " ms)";
			const QString elided =
				p.fontMetrics().elidedText(text, Qt::ElideRight, static_cast<int>(r.width() - 8.0));
			p.setPen(QColor(0xff, 0xff, 0xff));
			p.drawText(r.adjusted(4.0, 0.0, -4.0, 0.0), Qt::AlignLeft | Qt::AlignVCenter, elided);
		}
	}

	const GpuFlameGraphLayout::LayoutResult *layout = nullptr;
	GpuFlameGraphLayout::LayoutMetrics metrics;
	uint64_t budgetNs = 16666667;
	int targetHeight = 140;
	bool zoomed = false;
	int hoveredBarId = -1;
};

/* A label for text that changes many times per second. A QLabel asks every
 * parent for a new layout on each new text. This has no layout, so that request
 * ends here, and it asks for one only when the text needs another height. */
class GpuFlameGraphWidget::TextPanel : public QWidget {
public:
	TextPanel(const char *labelName, QWidget *parent) : QWidget(parent), label(new QLabel(this))
	{
		label->setObjectName(labelName);
		label->setWordWrap(true);
		QSizePolicy policy(QSizePolicy::Preferred, QSizePolicy::Preferred);
		policy.setHeightForWidth(true);
		setSizePolicy(policy);
		hide();
	}

	QLabel *Label() const { return label; }

	/* An empty text hides the panel. Returns whether the parent has to lay
	 * out again. */
	bool SetText(const QString &text)
	{
		const bool wasHidden = isHidden();
		label->setText(text);
		setVisible(!text.isEmpty());
		if (isHidden() || wasHidden) {
			return isHidden() != wasHidden;
		}
		return RequestNewHeight();
	}

	QSize sizeHint() const override { return label->sizeHint(); }
	QSize minimumSizeHint() const override { return label->minimumSizeHint(); }
	bool hasHeightForWidth() const override { return true; }
	int heightForWidth(int w) const override { return label->heightForWidth(w); }

protected:
	bool event(QEvent *event) override
	{
		/* From the label: a new text, or a theme with another font. */
		if (event->type() == QEvent::LayoutRequest) {
			RequestNewHeight();
		}
		return QWidget::event(event);
	}

	void resizeEvent(QResizeEvent *) override
	{
		label->setGeometry(rect());
		textHeight = label->heightForWidth(width());
	}

private:
	bool RequestNewHeight()
	{
		const int newHeight = label->heightForWidth(width());
		if (newHeight == textHeight) {
			return false;
		}
		textHeight = newHeight;
		updateGeometry();
		return true;
	}

	/* What the text needs. The panel can be taller. */
	int textHeight = -1;
	QLabel *label;
};

GpuFlameGraphWidget::GpuFlameGraphWidget(QWidget *parent, Backend backendIn)
	: QWidget(parent),
	  backend(backendIn.acquire ? std::move(backendIn) : DefaultLibobsBackend())
{
	setObjectName("GpuFlameGraphWidget");
	setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Minimum);

	auto *root = new QVBoxLayout(this);
	root->setContentsMargins(6, 6, 6, 6);
	root->setSpacing(6);

	// Toolbar: Pause/Resume, 60f Avg EMA toggle, Reset Zoom
	auto *toolbar = new QHBoxLayout();
	toolbar->setSpacing(8);

	pauseButton = new QPushButton(FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.Pause", "Pause"), this);
	connect(pauseButton, &QPushButton::clicked, this, &GpuFlameGraphWidget::OnPauseToggled);
	toolbar->addWidget(pauseButton);

	emaCheckbox = new QCheckBox(FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.Ema60", "60f Avg"), this);
	emaCheckbox->setChecked(true);
	connect(emaCheckbox, &QCheckBox::toggled, this, &GpuFlameGraphWidget::OnEmaToggled);
	toolbar->addWidget(emaCheckbox);

	budgetCheckbox =
		new QCheckBox(FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.ShowBudget", "Show frame budget"), this);
	budgetCheckbox->setChecked(false);
	connect(budgetCheckbox, &QCheckBox::toggled, this, &GpuFlameGraphWidget::OnBudgetToggled);
	toolbar->addWidget(budgetCheckbox);

	resetZoomButton =
		new QPushButton(FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.ResetZoom", "Reset Zoom"), this);
	resetZoomButton->setEnabled(false);
	connect(resetZoomButton, &QPushButton::clicked, this, &GpuFlameGraphWidget::OnResetZoom);
	toolbar->addWidget(resetZoomButton);

	toolbar->addStretch(1);
	root->addLayout(toolbar);

	noticeLabel = new QLabel(this);
	noticeLabel->setWordWrap(true);
	root->addWidget(noticeLabel);

	headline = new TextPanel("gpuFlameGraphHeadline", this);
	QFont headlineFont = headline->Label()->font();
	headlineFont.setBold(true);
	headline->Label()->setFont(headlineFont);
	root->addWidget(headline);

	canvas = new FlameCanvas(this);
	canvas->setObjectName("gpuFlameGraphCanvas");
	canvas->onHover = [this](const GpuFlameGraphLayout::LayoutBar *bar) {
		if (bar) {
			hoverReadoutLabel->setText(
				QString::fromStdString(GpuFlameGraphLayout::FormatHoverReadout(*bar)));
		} else {
			hoverReadoutLabel->setText(
				FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.HoverHint",
					"Hover a bar for GPU self/total time & VRAM; click to zoom subtree."));
		}
	};
	canvas->onZoom = [this](const std::vector<int> &path) {
		zoomPath = path;
		resetZoomButton->setEnabled(!zoomPath.empty());
		RebuildLayout();
	};
	canvas->onResetZoom = [this]() {
		OnResetZoom();
	};
	canvas->onResize = [this]() {
		RebuildLayout();
	};
	root->addWidget(canvas, 1);

	hoverReadoutLabel = new QLabel(FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.HoverHint",
					       "Hover a bar for GPU self/total time & VRAM; click to zoom subtree."),
				       this);
	hoverReadoutLabel->setWordWrap(true);
	root->addWidget(hoverReadoutLabel);

	topPasses = new TextPanel("gpuFlameGraphTopPasses", this);
	topPasses->Label()->setTextFormat(Qt::RichText);
	root->addWidget(topPasses);

	pollTimer = new QTimer(this);
	connect(pollTimer, &QTimer::timeout, this, &GpuFlameGraphWidget::OnPollTick);

	RefreshNotice();
	RebuildLayout();
}

GpuFlameGraphWidget::~GpuFlameGraphWidget()
{
	if (pollTimer) {
		pollTimer->stop();
	}
	if (consumerAcquired) {
		consumerAcquired = false;
		if (backend.release) {
			backend.release();
		}
	}
}

void GpuFlameGraphWidget::SetExpanded(bool expandedIn)
{
	if (expanded == expandedIn) {
		return;
	}
	expanded = expandedIn;
	ReconcileLiveState();
	if (expanded && externalGpuPercentPending) {
		RebuildLayout();
	}
}

void GpuFlameGraphWidget::SetHostShown(bool shownIn)
{
	if (hostShown == shownIn) {
		return;
	}
	hostShown = shownIn;
	ReconcileLiveState();
}

void GpuFlameGraphWidget::SetGpuPassTimersSupported(bool supported)
{
	if (gpuPassTimersSupported == supported) {
		return;
	}
	gpuPassTimersSupported = supported;
	ReconcileLiveState();
}

void GpuFlameGraphWidget::SetExternalGpuPercent(std::optional<double> externalPercent)
{
	if (externalGpuPercent == externalPercent) {
		return;
	}
	externalGpuPercent = externalPercent;
	externalGpuPercentPending = true;
	if (expanded && !paused) {
		RebuildLayout();
	}
}

bool GpuFlameGraphWidget::IsPollTimerActive() const
{
	return pollTimer && pollTimer->isActive();
}

QString GpuFlameGraphWidget::NoticeText() const
{
	return noticeLabel ? noticeLabel->text() : QString();
}

void GpuFlameGraphWidget::hideEvent(QHideEvent *event)
{
	QWidget::hideEvent(event);
	if (consumerAcquired) {
		hostShown = false;
		ReconcileLiveState();
	}
}

void GpuFlameGraphWidget::ReconcileLiveState()
{
	const bool shouldBeActive =
		GpuFlameGraphLayout::ShouldActivateLiveProfiler(expanded, hostShown, paused, gpuPassTimersSupported);

	if (shouldBeActive && !consumerAcquired) {
		consumerAcquired = true;
		if (backend.acquire) {
			backend.acquire();
		}
	} else if (!shouldBeActive && consumerAcquired) {
		consumerAcquired = false;
		if (backend.release) {
			backend.release();
		}
	}

	const int interval = GpuFlameGraphLayout::PollIntervalMs(shouldBeActive);
	if (pollTimer) {
		if (interval == 0) {
			pollTimer->stop();
		} else if (!pollTimer->isActive()) {
			pollTimer->start(interval);
		}
	}

	RefreshNotice();
	if (shouldBeActive) {
		OnPollTick();
	}
}

void GpuFlameGraphWidget::RefreshNotice()
{
	if (!noticeLabel) {
		return;
	}
	if (!gpuPassTimersSupported) {
		noticeLabel->setText(FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.Unsupported",
					     "Per-pass GPU timers are unavailable on the current graphics backend."));
	} else if (paused) {
		noticeLabel->setText(FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.PausedNotice",
					     "Paused — GPU pass timers stopped (0% timer overhead)."));
	} else if (consumerAcquired) {
		noticeLabel->setText(
			FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.ActiveNotice",
				"GPU pass timing active while expanded; stops immediately when collapsed."));
	} else {
		noticeLabel->setText(
			FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.IdleNotice", "Idle — GPU pass timers off."));
	}
}

void GpuFlameGraphWidget::OnPollTick()
{
	if (!consumerAcquired || !backend.fetchTreeJson) {
		return;
	}
	const std::string json = backend.fetchTreeJson();
	if (!json.empty()) {
		UpdateSnapshotFromJson(json);
	}
}

void GpuFlameGraphWidget::OnPauseToggled()
{
	paused = !paused;
	pauseButton->setText(paused ? FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.Resume", "Resume")
				    : FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.Pause", "Pause"));
	ReconcileLiveState();
}

void GpuFlameGraphWidget::OnEmaToggled(bool checked)
{
	useEma = checked;
	RebuildLayout();
}

void GpuFlameGraphWidget::OnBudgetToggled(bool checked)
{
	scaleMode = checked ? GpuFlameGraphLayout::ScaleMode::FrameBudget : GpuFlameGraphLayout::ScaleMode::FitWork;
	RebuildLayout();
}

QString GpuFlameGraphWidget::HeadlineText() const
{
	if (snapshot.passes.empty()) {
		return {}; // the canvas says it is waiting
	}
	const uint64_t budgetNs = snapshot.frameBudgetNs > 0 ? snapshot.frameBudgetNs : 16666667ULL;
	const uint64_t obsNs = GpuFlameGraphLayout::ComputeRootTotalNs(snapshot, nullptr, useEma);
	const double share = static_cast<double>(obsNs) * 100.0 / static_cast<double>(budgetNs);
	return FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.Headline",
		       "OBS GPU %1 ms per frame · %2% of the %3 ms frame budget")
		.arg(QString::number(static_cast<double>(obsNs) / 1000000.0, 'f', 2), QString::number(share, 'f', 1),
		     QString::number(static_cast<double>(budgetNs) / 1000000.0, 'f', 1));
}

QString GpuFlameGraphWidget::TopPassesHtml() const
{
	const auto rows = GpuFlameGraphLayout::TopPasses(snapshot, useEma, kTopPassRows);
	if (rows.empty()) {
		return {};
	}
	QString html =
		"<b>" +
		FlameTr("Basic.StatusBar.GpuInspector.FlameGraph.TopPasses", "Top passes by self time").toHtmlEscaped() +
		"</b><table cellspacing='0' cellpadding='2'>";
	for (const auto &row : rows) {
		QString name = QString::fromStdString(row.name).toHtmlEscaped();
		if (!row.parent.empty()) {
			name += " <span style='color:gray'>(" + QString::fromStdString(row.parent).toHtmlEscaped() +
				")</span>";
		}
		html += "<tr><td>" + name + "</td><td align='right'>&nbsp;" +
			QString::number(static_cast<double>(row.selfNs) / 1000000.0, 'f', 3) +
			" ms</td><td align='right'>&nbsp;" + QString::number(row.sharePercent, 'f', 1) + "%</td></tr>";
	}
	return html + "</table>";
}

void GpuFlameGraphWidget::OnResetZoom()
{
	zoomPath.clear();
	resetZoomButton->setEnabled(false);
	RebuildLayout();
}

void GpuFlameGraphWidget::UpdateSnapshotFromJson(const std::string &json)
{
	if (json == lastJson) {
		return;
	}
	UpdateSnapshot(ParseSnapshotJson(json));
	lastJson = json;
}

void GpuFlameGraphWidget::UpdateSnapshot(GpuFlameGraphLayout::FlameSnapshot snap)
{
	lastJson.clear();
	snapshot = std::move(snap);
	RebuildLayout();
}

void GpuFlameGraphWidget::RebuildLayout()
{
	const double canvasW = canvas ? static_cast<double>(std::max(100, canvas->width())) : 500.0;
	layout = GpuFlameGraphLayout::ComputeLayout(snapshot, canvasW, useEma, zoomPath, externalGpuPercent, scaleMode);
	externalGpuPercentPending = false;

	bool resized = headline->SetText(HeadlineText());
	resized |= topPasses->SetText(TopPassesHtml());
	resized |= canvas->SetData(&layout, snapshot.frameBudgetNs, !zoomPath.empty());
	if (!resized) {
		return;
	}
	updateGeometry();
	if (QLayout *wl = QWidget::layout()) {
		wl->invalidate();
		wl->activate();
	}
	if (QWidget *p = parentWidget()) {
		p->updateGeometry();
	}
}

GpuFlameGraphLayout::FlameSnapshot GpuFlameGraphWidget::ParseSnapshotJson(const std::string &json)
{
	GpuFlameGraphLayout::FlameSnapshot snap;
	const QJsonObject obj = QJsonDocument::fromJson(QByteArray(json.c_str())).object();
	snap.active = obj["active"].toBool(false);
	snap.consumers = static_cast<uint64_t>(std::max(0.0, obj["consumers"].toDouble(0.0)));
	snap.frameIndex = static_cast<uint64_t>(std::max(0.0, obj["frame_index"].toDouble(0.0)));
	snap.skippedFrames = static_cast<uint64_t>(std::max(0.0, obj["skipped_frames"].toDouble(0.0)));
	snap.frameBudgetNs = static_cast<uint64_t>(std::max(0.0, obj["frame_budget_ns"].toDouble(16666667.0)));
	snap.totalGpuNs = static_cast<uint64_t>(std::max(0.0, obj["total_gpu_ns"].toDouble(0.0)));
	snap.emaTotalGpuNs = static_cast<uint64_t>(std::max(0.0, obj["ema_total_gpu_ns"].toDouble(0.0)));
	if (obj["adapter_id"].isString()) {
		snap.adapterId = obj["adapter_id"].toString().toStdString();
	}

	const QJsonArray passes = obj["passes"].toArray();
	for (const auto pv : passes) {
		snap.passes.push_back(ParsePassNode(pv.toObject()));
	}

	const QJsonArray encodeLane = obj["encode_lane"].toArray();
	for (const auto ev : encodeLane) {
		const QJsonObject eo = ev.toObject();
		GpuFlameGraphLayout::EncodeSpan enc;
		enc.name = eo["name"].toString().toStdString();
		enc.plugin = eo["plugin"].toString().toStdString();
		if (eo["adapter_id"].isString()) {
			enc.adapterId = eo["adapter_id"].toString().toStdString();
		}
		enc.frameNs = static_cast<uint64_t>(std::max(0.0, eo["frame_ns"].toDouble(0.0)));
		enc.emaNs = static_cast<uint64_t>(std::max(0.0, eo["ema_ns"].toDouble(0.0)));
		enc.maxNs = static_cast<uint64_t>(std::max(0.0, eo["max_ns"].toDouble(0.0)));
		enc.calls = static_cast<uint64_t>(std::max(0.0, eo["calls"].toDouble(0.0)));
		snap.encodeLane.push_back(std::move(enc));
	}

	if (obj["cross_adapter_transfer"].isObject()) {
		const QJsonObject xo = obj["cross_adapter_transfer"].toObject();
		GpuFlameGraphLayout::CrossAdapterTransfer xfer;
		xfer.sourceAdapterId = xo["source_adapter_id"].toString().toStdString();
		xfer.destAdapterId = xo["dest_adapter_id"].toString().toStdString();
		xfer.copyLatencyNs = static_cast<uint64_t>(std::max(0.0, xo["copy_latency_ns"].toDouble(0.0)));
		xfer.throughputMbS = xo["throughput_mb_s"].toDouble(0.0);
		xfer.droppedOffloads = static_cast<uint64_t>(std::max(0.0, xo["dropped_offloads"].toDouble(0.0)));
		xfer.transport = xo["transport"].toString().toStdString();
		snap.crossAdapterTransfer = std::move(xfer);
	}

	return snap;
}
