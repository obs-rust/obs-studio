#include "frontend/build/frontend-gpu-status.pch.hpp"

namespace {

QColor InspectorStateColor(GpuStatus::State state)
{
	switch (state) {
	case GpuStatus::State::Green:
		return QColor(0x2e, 0xa0, 0x43);
	case GpuStatus::State::Yellow:
		return QColor(0xd2, 0x99, 0x22);
	case GpuStatus::State::Red:
		return QColor(0xd9, 0x30, 0x25);
	}
	return QColor(0xd9, 0x30, 0x25);
}

QString TrKey(const char *key, const char *fallback)
{
	const char *text = nullptr;
	if (App() && App()->TranslateString(key, &text) && text && *text) {
		return QString::fromUtf8(text);
	}
	return QString::fromUtf8(fallback);
}

QFrame *MakeSectionCard(QWidget *parent, const QString &title, QVBoxLayout **bodyLayoutOut)
{
	auto *card = new QFrame(parent);
	card->setFrameShape(QFrame::StyledPanel);
	card->setFrameShadow(QFrame::Plain);

	auto *outer = new QVBoxLayout(card);
	outer->setContentsMargins(10, 8, 10, 8);
	outer->setSpacing(6);

	auto *heading = new QLabel(title, card);
	QFont headingFont = heading->font();
	headingFont.setBold(true);
	heading->setFont(headingFont);
	outer->addWidget(heading);

	auto *body = new QVBoxLayout();
	body->setContentsMargins(0, 0, 0, 0);
	body->setSpacing(4);
	outer->addLayout(body);

	*bodyLayoutOut = body;
	return card;
}

QLabel *MakeBadgeLabel(const QString &text, bool accent, QWidget *parent)
{
	auto *badge = new QLabel(text, parent);
	badge->setStyleSheet(accent ? "QLabel { padding: 1px 6px; border-radius: 3px; "
				      "background-color: palette(highlight); color: palette(highlighted-text); "
				      "font-weight: bold; }"
				    : "QLabel { padding: 1px 6px; border-radius: 3px; "
				      "border: 1px solid palette(mid); }");
	return badge;
}

struct ComboItem {
	QString label;
	QString data;
};

/* Shows `items` with `index` selected. Items that are already there stay, and a
 * list that the user has open is left alone until the next refresh. */
void SyncCombo(QComboBox *combo, const std::vector<ComboItem> &items, int index)
{
	if (combo->view()->isVisible()) {
		return;
	}
	bool same = combo->count() == static_cast<int>(items.size());
	for (int i = 0; same && i < combo->count(); i++) {
		const auto &item = items[static_cast<std::size_t>(i)];
		same = combo->itemText(i) == item.label && combo->itemData(i).toString() == item.data;
	}
	if (!same) {
		combo->clear();
		for (const auto &item : items) {
			combo->addItem(item.label, item.data);
		}
	}
	combo->setCurrentIndex(index);
}

/* The GPU to save for `chosen`. An open list can still offer a GPU that has
 * gone: then the saved one stays if it is there, else auto (empty). */
std::string PresentTarget(const GpuStatusViewModel::ReportModel &model, const std::string &chosen)
{
	const auto candidates = GpuStatusViewModel::SecondaryGpuCandidates(model);
	const auto present = [&candidates](const std::string &id) {
		return std::any_of(candidates.begin(), candidates.end(), [&id](const auto *gpu) {
			return GpuStatusViewModel::EqualsAsciiCaseInsensitive(gpu->id, id);
		});
	};
	if (chosen.empty() || present(chosen)) {
		return chosen;
	}
	const std::string saved = GpuStatus::LoadOffloadConfig().targetAdapterId;
	return present(saved) ? saved : std::string();
}

} // namespace

OBSGpuStatusDialog::OBSGpuStatusDialog(QWidget *parent, QueryFn queryFnIn)
	: QDialog(parent),
	  queryFn(queryFnIn ? std::move(queryFnIn) : QueryFn([]() { return GpuStatus::Query(); }))
{
	setObjectName("OBSGpuStatusDialog");
	setWindowTitle(TrKey("Basic.StatusBar.GpuInspector.Title", "GPU Inspector"));
	setModal(false);
	setAttribute(Qt::WA_DeleteOnClose);
	resize(640, 560);

	auto *root = new QVBoxLayout(this);
	root->setContentsMargins(12, 12, 12, 12);
	root->setSpacing(10);

	// Header strip: indicator dot + summary + active adapter
	auto *headerRow = new QHBoxLayout();
	headerRow->setSpacing(10);
	statusDotLabel = new QLabel(this);
	statusDotLabel->setFixedSize(16, 16);
	headerRow->addWidget(statusDotLabel, 0, Qt::AlignTop);

	auto *headerText = new QVBoxLayout();
	headerText->setSpacing(2);
	summaryLabel = new QLabel(this);
	summaryLabel->setWordWrap(true);
	QFont summaryFont = summaryLabel->font();
	summaryFont.setBold(true);
	summaryLabel->setFont(summaryFont);
	headerText->addWidget(summaryLabel);

	adapterLabel = new QLabel(this);
	adapterLabel->setWordWrap(true);
	headerText->addWidget(adapterLabel);

	headerRow->addLayout(headerText, 1);
	root->addLayout(headerRow);

	// Scrollable inspector body
	auto *scroll = new QScrollArea(this);
	scroll->setWidgetResizable(true);
	scroll->setFrameShape(QFrame::NoFrame);

	auto *scrollContent = new QWidget(scroll);
	auto *contentLayout = new QVBoxLayout(scrollContent);
	contentLayout->setContentsMargins(0, 0, 0, 0);
	contentLayout->setSpacing(10);

	// Idle-dGPU advisory banner (only visible when idleDgpuAdvisory == true)
	idleDgpuBanner = new QFrame(scrollContent);
	idleDgpuBanner->setObjectName("idleDgpuAdvisoryBanner");
	idleDgpuBanner->setFrameShape(QFrame::StyledPanel);
	idleDgpuBanner->setStyleSheet(
		"QFrame#idleDgpuAdvisoryBanner { border: 1px solid #d29922; border-radius: 4px; }");
	auto *bannerLayout = new QVBoxLayout(idleDgpuBanner);
	bannerLayout->setContentsMargins(10, 8, 10, 8);
	bannerLayout->setSpacing(4);

	idleDgpuLabel =
		new QLabel(TrKey("Basic.StatusBar.GpuInspector.IdleDgpu.Banner",
				 "OBS is rendering on an integrated GPU while a discrete GPU is idle. "
				 "Switching OBS to the discrete GPU may improve compositing and encoding headroom."),
			   idleDgpuBanner);
	idleDgpuLabel->setWordWrap(true);
	bannerLayout->addWidget(idleDgpuLabel);

	switchHelpToggle = new QToolButton(idleDgpuBanner);
	switchHelpToggle->setText(TrKey("Basic.StatusBar.GpuInspector.IdleDgpu.HowToSwitch", "How to switch GPU"));
	switchHelpToggle->setCheckable(true);
	switchHelpToggle->setChecked(false);
	switchHelpToggle->setArrowType(Qt::RightArrow);
	switchHelpToggle->setToolButtonStyle(Qt::ToolButtonTextBesideIcon);
	switchHelpToggle->setAutoRaise(true);
	connect(switchHelpToggle, &QToolButton::toggled, this, &OBSGpuStatusDialog::OnSwitchHelpToggled);
	bannerLayout->addWidget(switchHelpToggle, 0, Qt::AlignLeft);

	switchHelpLabel = new QLabel(
		TrKey("Basic.StatusBar.GpuInspector.IdleDgpu.Instructions",
		      "Select your discrete GPU in your operating system's graphics preferences for OBS, "
		      "or launch OBS with your driver's discrete-GPU offload setting, then restart OBS. "
		      "Note: Display Capture on some hybrid laptops requires the GPU wired to the internal display."),
		idleDgpuBanner);
	switchHelpLabel->setWordWrap(true);
	switchHelpLabel->setVisible(false);
	bannerLayout->addWidget(switchHelpLabel);

	idleDgpuBanner->setVisible(false);
	contentLayout->addWidget(idleDgpuBanner);

	// Offload saturation advisory banner (primary GPU >95% while secondary GPU is idle)
	offloadSaturationBanner = new QFrame(scrollContent);
	offloadSaturationBanner->setObjectName("offloadSaturationBanner");
	offloadSaturationBanner->setFrameShape(QFrame::StyledPanel);
	offloadSaturationBanner->setStyleSheet(
		"QFrame#offloadSaturationBanner { border: 1px solid #d29922; border-radius: 4px; }");
	auto *satLayout = new QVBoxLayout(offloadSaturationBanner);
	satLayout->setContentsMargins(10, 8, 10, 8);
	satLayout->setSpacing(4);
	offloadSaturationLabel =
		new QLabel(TrKey("Basic.StatusBar.GpuInspector.Offload.SaturationBanner",
				 "Primary GPU is saturated (>95%) while a secondary GPU is idle. "
				 "Enable Split-GPU Offload below to move hardware encoding to the secondary GPU."),
			   offloadSaturationBanner);
	offloadSaturationLabel->setWordWrap(true);
	satLayout->addWidget(offloadSaturationLabel);
	offloadSaturationBanner->setVisible(false);
	contentLayout->addWidget(offloadSaturationBanner);

	// System GPUs (Live · 1s)
	systemGpusCard = MakeSectionCard(
		scrollContent, TrKey("Basic.StatusBar.GpuInspector.Section.SystemGpus", "System GPUs (Live · 1s)"),
		&systemGpusLayout);
	systemGpusCard->setVisible(false);
	contentLayout->addWidget(systemGpusCard);

	// Split-GPU / PCIe Offload (#6894)
	QVBoxLayout *splitGpuBodyLayout = nullptr;
	splitGpuCard = MakeSectionCard(
		scrollContent, TrKey("Basic.StatusBar.GpuInspector.Section.SplitGpu", "Split-GPU / PCIe Offload"),
		&splitGpuBodyLayout);
	splitGpuCard->setObjectName("splitGpuOffloadCard");
	splitGpuTelemetryLayout = new QVBoxLayout();
	splitGpuTelemetryLayout->setContentsMargins(0, 0, 0, 0);
	splitGpuTelemetryLayout->setSpacing(6);
	splitGpuBodyLayout->addLayout(splitGpuTelemetryLayout);

	splitGpuControlsWidget = new QWidget(splitGpuCard);
	auto *controlsLayout = new QVBoxLayout(splitGpuControlsWidget);
	controlsLayout->setContentsMargins(0, 4, 0, 0);
	controlsLayout->setSpacing(6);

	offloadEnableCheck = new QCheckBox(TrKey("Basic.StatusBar.GpuInspector.Offload.Enable",
						 "Offload hardware encoding to secondary GPU"),
					   splitGpuControlsWidget);
	connect(offloadEnableCheck, &QCheckBox::toggled, this, &OBSGpuStatusDialog::OnOffloadConfigChanged);
	controlsLayout->addWidget(offloadEnableCheck);

	auto *pickerRow = new QHBoxLayout();
	pickerRow->setContentsMargins(0, 0, 0, 0);
	pickerRow->setSpacing(8);

	auto *targetLabel = new QLabel(TrKey("Basic.StatusBar.GpuInspector.Offload.TargetGpu", "Encode GPU:"),
				       splitGpuControlsWidget);
	offloadTargetCombo = new QComboBox(splitGpuControlsWidget);
	connect(offloadTargetCombo, &QComboBox::currentIndexChanged, this, &OBSGpuStatusDialog::OnOffloadConfigChanged);
	pickerRow->addWidget(targetLabel);
	pickerRow->addWidget(offloadTargetCombo, 1);

	auto *policyLabel =
		new QLabel(TrKey("Basic.StatusBar.GpuInspector.Offload.Policy", "Transfer:"), splitGpuControlsWidget);
	offloadPolicyCombo = new QComboBox(splitGpuControlsWidget);
	connect(offloadPolicyCombo, &QComboBox::currentIndexChanged, this, &OBSGpuStatusDialog::OnOffloadConfigChanged);
	pickerRow->addWidget(policyLabel);
	pickerRow->addWidget(offloadPolicyCombo, 1);

	controlsLayout->addLayout(pickerRow);
	splitGpuControlsWidget->setVisible(false);
	splitGpuBodyLayout->addWidget(splitGpuControlsWidget);
	splitGpuCard->setVisible(false);
	contentLayout->addWidget(splitGpuCard);

	// Active GPU Engines
	enginesCard = MakeSectionCard(scrollContent,
				      TrKey("Basic.StatusBar.GpuInspector.Section.Engines", "Active GPU Engines"),
				      &enginesLayout);
	enginesCard->setVisible(false);
	contentLayout->addWidget(enginesCard);

	// Top GPU Consumers
	consumersCard = MakeSectionCard(scrollContent,
					TrKey("Basic.StatusBar.GpuInspector.Section.TopConsumers", "Top GPU Consumers"),
					&consumersLayout);
	consumersCard->setVisible(false);
	contentLayout->addWidget(consumersCard);

	// Default-collapsed Live GPU Flame Graph slot (ready for Step 7 GpuFlameGraphWidget)
	flameGraphGroup = new idian::CollapsibleGroup(scrollContent);
	flameGraphGroup->setObjectName("gpuFlameGraphGroup");
	flameGraphGroup->row()->layout()->insertWidget(
		0, new idian::RowInfo(flameGraphGroup->row(),
				      TrKey("Basic.StatusBar.GpuInspector.Section.FlameGraph", "Live GPU Flame Graph"),
				      TrKey("Basic.StatusBar.GpuInspector.FlameGraph.Subtitle",
					    "Expand to inspect per-pass GPU timings (zero overhead while collapsed)")));
	auto *placeholderLabel = new QLabel(TrKey("Basic.StatusBar.GpuInspector.FlameGraph.Placeholder",
						  "Live GPU flame graph view attaches here when available."),
					    flameGraphGroup);
	placeholderLabel->setWordWrap(true);
	flameGraphPlaceholder = placeholderLabel;
	flameGraphGroup->list()->addRow(flameGraphPlaceholder);
	flameGraphGroup->setExpanded(false);
	flameGraph = new GpuFlameGraphWidget(flameGraphGroup);
	SetFlameGraphWidget(flameGraph);
	connect(flameGraphGroup, &idian::CollapsibleGroup::expandedChanged, this, [this](bool expanded) {
		SetCompactMode(expanded);
		if (flameGraph) {
			flameGraph->SetExpanded(expanded);
		}
	});
	contentLayout->addWidget(flameGraphGroup);

	// Existing Software-rendering causes
	QVBoxLayout *causesLayout = nullptr;
	causesCard = MakeSectionCard(scrollContent, TrKey("Basic.StatusBar.GpuStatus.Causes", "Likely causes:"),
				     &causesLayout);
	causesBodyLabel = new QLabel(causesCard);
	causesBodyLabel->setWordWrap(true);
	causesBodyLabel->setTextFormat(Qt::RichText);
	causesLayout->addWidget(causesBodyLabel);
	causesCard->setVisible(false);
	contentLayout->addWidget(causesCard);

	// Existing Graphics log excerpt
	QVBoxLayout *logLayout = nullptr;
	logCard = MakeSectionCard(scrollContent, TrKey("Basic.StatusBar.GpuStatus.Log", "From the log:"), &logLayout);
	logTextEdit = new QPlainTextEdit(logCard);
	logTextEdit->setReadOnly(true);
	logTextEdit->setMaximumHeight(130);
	logLayout->addWidget(logTextEdit);
	logCard->setVisible(false);
	contentLayout->addWidget(logCard);

	contentLayout->addStretch(1);
	scroll->setWidget(scrollContent);
	root->addWidget(scroll, 1);

	// Footer buttons: Copy Diagnostics + Close
	auto *footer = new QHBoxLayout();
	copyDiagnosticsButton =
		new QPushButton(TrKey("Basic.StatusBar.GpuInspector.CopyDiagnostics", "Copy Diagnostics"), this);
	connect(copyDiagnosticsButton, &QPushButton::clicked, this, &OBSGpuStatusDialog::OnCopyDiagnostics);
	footer->addWidget(copyDiagnosticsButton);
	footer->addStretch(1);

	closeButton = new QPushButton(TrKey("Close", "Close"), this);
	connect(closeButton, &QPushButton::clicked, this, &QDialog::close);
	footer->addWidget(closeButton);
	root->addLayout(footer);

	refreshTimer = new QTimer(this);
	connect(refreshTimer, &QTimer::timeout, this, &OBSGpuStatusDialog::OnRefreshTick);

	RefreshNow();
}

OBSGpuStatusDialog::~OBSGpuStatusDialog()
{
	if (refreshTimer) {
		refreshTimer->stop();
	}
}

void OBSGpuStatusDialog::SetCompactMode(bool compact)
{
	if (compactMode == compact) {
		return;
	}
	compactMode = compact;
	Refresh(lastInfo);
}

void OBSGpuStatusDialog::SetFlameGraphWidget(QWidget *widget)
{
	if (!flameGraphGroup || !widget) {
		return;
	}
	if (flameGraphPlaceholder) {
		flameGraphPlaceholder->hide();
	}
	flameGraphWidget = widget;
	flameGraphGroup->list()->addRow(widget);
}

GpuFlameGraphWidget *OBSGpuStatusDialog::FlameGraph() const
{
	return flameGraph;
}

bool OBSGpuStatusDialog::IsRefreshTimerActive() const
{
	return refreshTimer && refreshTimer->isActive();
}

bool OBSGpuStatusDialog::IsIdleDgpuBannerVisible() const
{
	return idleDgpuBanner && !idleDgpuBanner->isHidden();
}

bool OBSGpuStatusDialog::IsOffloadSaturationBannerVisible() const
{
	return offloadSaturationBanner && !offloadSaturationBanner->isHidden();
}

bool OBSGpuStatusDialog::IsSystemGpusCardVisible() const
{
	return systemGpusCard && !systemGpusCard->isHidden();
}

bool OBSGpuStatusDialog::IsSplitGpuCardVisible() const
{
	return splitGpuCard && !splitGpuCard->isHidden();
}

bool OBSGpuStatusDialog::IsSplitGpuControlsVisible() const
{
	return splitGpuControlsWidget && !splitGpuControlsWidget->isHidden();
}

bool OBSGpuStatusDialog::IsEnginesCardVisible() const
{
	return enginesCard && !enginesCard->isHidden();
}

bool OBSGpuStatusDialog::IsTopConsumersCardVisible() const
{
	return consumersCard && !consumersCard->isHidden();
}

void OBSGpuStatusDialog::showEvent(QShowEvent *event)
{
	QDialog::showEvent(event);
	dialogShown = true;
	ApplyRefreshTimer(true);
	if (flameGraph) {
		flameGraph->SetHostShown(true);
	}
	RefreshNow();
}

void OBSGpuStatusDialog::hideEvent(QHideEvent *event)
{
	QDialog::hideEvent(event);
	dialogShown = false;
	ApplyRefreshTimer(false);
	if (flameGraph) {
		flameGraph->SetHostShown(false);
	}
}

void OBSGpuStatusDialog::closeEvent(QCloseEvent *event)
{
	dialogShown = false;
	ApplyRefreshTimer(false);
	if (flameGraph) {
		flameGraph->SetHostShown(false);
	}
	QDialog::closeEvent(event);
}

void OBSGpuStatusDialog::ApplyRefreshTimer(bool shown)
{
	if (!refreshTimer) {
		return;
	}
	const int interval =
		GpuStatusViewModel::DialogRefreshIntervalMs(GpuStatus::Available() || bool(queryFn), shown);
	if (interval == 0) {
		refreshTimer->stop();
	} else if (!refreshTimer->isActive()) {
		refreshTimer->start(interval);
	}
}

void OBSGpuStatusDialog::OnRefreshTick()
{
	if (!dialogShown) {
		ApplyRefreshTimer(false);
		return;
	}
	RefreshNow();
}

void OBSGpuStatusDialog::RefreshNow()
{
	if (queryFn) {
		Refresh(queryFn());
	}
}

void OBSGpuStatusDialog::Refresh(const GpuStatus::Info &info)
{
	lastInfo = info;

	// Status dot
	QPixmap dot(14, 14);
	dot.fill(Qt::transparent);
	QPainter p(&dot);
	p.setRenderHint(QPainter::Antialiasing);
	p.setPen(Qt::NoPen);
	p.setBrush(InspectorStateColor(info.state));
	p.drawEllipse(1, 1, 12, 12);
	p.end();
	statusDotLabel->setPixmap(dot);

	summaryLabel->setText(info.summary.isEmpty() ? info.label : info.summary);
	const QString adapterText = info.adapter.isEmpty() ? QString("-") : info.adapter;
	adapterLabel->setText(TrKey("Basic.StatusBar.GpuStatus.Adapter", "Active adapter:") + " " + adapterText);

	const auto strings = GpuStatus::LocalizedStrings();
	const auto plan = GpuStatusViewModel::ComputeDialogPlan(info.model, strings);

	idleDgpuBanner->setVisible(plan.showIdleDgpuBanner);
	offloadSaturationBanner->setVisible(plan.showOffloadSaturationBanner);

	systemGpusCard->setVisible(plan.showSystemGpusCard);
	if (plan.showSystemGpusCard) {
		RebuildSystemGpus(info.model, strings);
	}

	splitGpuCard->setVisible(plan.showSplitGpuCard);
	if (plan.showSplitGpuCard) {
		RebuildSplitGpu(info.model, strings, plan);
	}

	enginesCard->setVisible(plan.showEnginesCard);
	if (plan.showEnginesCard) {
		RebuildEngines(info.model, strings);
	}

	consumersCard->setVisible(plan.showTopConsumersCard);
	if (plan.showTopConsumersCard) {
		RebuildTopConsumers(info.model, strings, plan);
	}

	causesCard->setVisible(plan.showCausesSection);
	if (plan.showCausesSection) {
		QString html = "<ul>";
		for (const QString &cause : info.causes) {
			html += "<li>" + cause.toHtmlEscaped() + "</li>";
		}
		html += "</ul>";
		causesBodyLabel->setText(html);
	}

	SyncLog(info.logLines, plan.showLogSection);

	if (flameGraph) {
		flameGraph->SetGpuPassTimersSupported(info.model.capabilities.gpuPassTimers);
		if (const auto *active = info.model.ActiveGpu(); active && active->utilization.has_value() &&
								 info.model.capabilities.perProcessUtilization &&
								 active->obsUtilization.has_value()) {
			const int other = std::max(0, *active->utilization - *active->obsUtilization);
			flameGraph->SetExternalGpuPercent(static_cast<double>(other));
		} else {
			flameGraph->SetExternalGpuPercent(std::nullopt);
		}
	}
}

void OBSGpuStatusDialog::SyncLog(const QStringList &lines, bool visible)
{
	logCard->setVisible(visible);
	if (!visible) {
		return;
	}
	/* Setting the text drops the user's selection and scroll position. */
	const QString log = lines.join("\n");
	if (log != shownLog) {
		shownLog = log;
		logTextEdit->setPlainText(log);
	}
}

void OBSGpuStatusDialog::ClearLayout(QVBoxLayout *layout)
{
	if (!layout) {
		return;
	}
	while (QLayoutItem *item = layout->takeAt(0)) {
		if (QWidget *w = item->widget()) {
			w->hide();
			w->setParent(nullptr);
			w->deleteLater();
		}
		delete item;
	}
}

static QWidget *BuildSystemGpuRow(const GpuStatusViewModel::AdapterSnapshot &gpu,
				  const GpuStatusViewModel::Capabilities &caps, bool splitRoles, bool compactMode,
				  const GpuStatusViewModel::Strings &strings, QWidget *parent)
{
	auto *rowWidget = new QWidget(parent);
	auto *rowLayout = new QVBoxLayout(rowWidget);
	rowLayout->setContentsMargins(0, compactMode ? 1 : 3, 0, compactMode ? 1 : 3);
	rowLayout->setSpacing(compactMode ? 2 : 4);

	auto *topLine = new QHBoxLayout();
	topLine->setSpacing(6);

	auto *nameLabel = new QLabel(QString::fromStdString(gpu.name), rowWidget);
	QFont nf = nameLabel->font();
	nf.setBold(gpu.roles.Any());
	nameLabel->setFont(nf);
	topLine->addWidget(nameLabel);

	if (const std::string pill = GpuStatusViewModel::RolePill(gpu.role, strings); !pill.empty()) {
		topLine->addWidget(MakeBadgeLabel(QString::fromStdString(pill), false, rowWidget));
	}
	for (const auto &badge : GpuStatusViewModel::FormatRoleBadges(gpu.roles, splitRoles, true, strings)) {
		topLine->addWidget(MakeBadgeLabel(QString::fromStdString(badge), true, rowWidget));
	}
	topLine->addStretch(1);

	const std::optional<int> util = gpu.utilization;
	const int clampedUtil = util.has_value() ? std::clamp(*util, 0, 100) : 0;
	const QString pctText = util.has_value() ? QString::number(clampedUtil) + "%" : QString("n/a");
	auto *pctLabel = new QLabel(pctText, rowWidget);
	QFont pf = pctLabel->font();
	pf.setBold(true);
	pctLabel->setFont(pf);
	topLine->addWidget(pctLabel);
	rowLayout->addLayout(topLine);

	if (compactMode) {
		return rowWidget;
	}

	auto *bar = new QProgressBar(rowWidget);
	bar->setRange(0, 100);
	bar->setValue(clampedUtil);
	bar->setTextVisible(false);
	bar->setFixedHeight(8);
	rowLayout->addWidget(bar);

	if (const auto &vram = gpu.vram; vram.has_value()) {
		if (const auto vramLine = GpuStatusViewModel::FormatVramSummaryLine(*vram, caps, strings, false);
		    vramLine.has_value()) {
			rowLayout->addWidget(new QLabel(QString::fromStdString(*vramLine), rowWidget));
		}
	}
	return rowWidget;
}

void OBSGpuStatusDialog::RebuildSystemGpus(const GpuStatusViewModel::ReportModel &model,
					   const GpuStatusViewModel::Strings &strings)
{
	ClearLayout(systemGpusLayout);
	const bool splitRoles = model.HasSplitPipelineRoles();
	for (const auto &gpu : model.gpus) {
		systemGpusLayout->addWidget(
			BuildSystemGpuRow(gpu, model.capabilities, splitRoles, compactMode, strings, systemGpusCard));
	}
}

static QFrame *MakeMetricTile(const QString &title, const QString &value, bool warn, QWidget *parent)
{
	auto *tile = new QFrame(parent);
	tile->setObjectName("offloadMetricTile");
	tile->setFrameShape(QFrame::StyledPanel);
	tile->setStyleSheet(warn ? "QFrame#offloadMetricTile { border: 1px solid #d29922; border-radius: 4px; }"
				 : "QFrame#offloadMetricTile { border: 1px solid palette(mid); border-radius: 4px; }");
	auto *vl = new QVBoxLayout(tile);
	vl->setContentsMargins(10, 6, 10, 6);
	vl->setSpacing(2);

	auto *lbl = new QLabel(title, tile);
	QFont lf = lbl->font();
	lf.setPointSizeF(std::max(8.0, lf.pointSizeF() - 1.0));
	lbl->setFont(lf);
	lbl->setStyleSheet("QLabel { color: palette(placeholder-text); border: none; background: transparent; }");
	vl->addWidget(lbl);

	auto *val = new QLabel(value, tile);
	QFont vf = val->font();
	vf.setBold(true);
	val->setFont(vf);
	val->setStyleSheet("QLabel { border: none; background: transparent; }");
	vl->addWidget(val);
	return tile;
}

void OBSGpuStatusDialog::RebuildSplitGpu(const GpuStatusViewModel::ReportModel &model,
					 const GpuStatusViewModel::Strings &strings,
					 const GpuStatusViewModel::DialogVisibilityPlan &plan)
{
	ClearLayout(splitGpuTelemetryLayout);

	if (const auto &xfer = model.crossAdapterTransfer; xfer.has_value()) {
		auto *headerWidget = new QWidget(splitGpuCard);
		auto *hl = new QHBoxLayout(headerWidget);
		hl->setContentsMargins(0, 0, 0, 0);
		hl->setSpacing(6);

		auto *activeBadge = new QLabel(QString::fromStdString(strings.offloadActiveBadge), headerWidget);
		activeBadge->setStyleSheet("QLabel { padding: 1px 6px; border-radius: 3px; "
					   "background-color: #2ea043; color: #ffffff; font-weight: bold; }");
		hl->addWidget(activeBadge);

		const QString transportText = xfer->transport.empty() ? QString("Async PCIe")
								      : QString::fromStdString(xfer->transport);
		hl->addWidget(MakeBadgeLabel(transportText, false, headerWidget));
		hl->addStretch(1);
		splitGpuTelemetryLayout->addWidget(headerWidget);

		auto *routeLabel = new QLabel(
			QString::fromStdString(GpuStatusViewModel::FormatOffloadRouteLabel(model, *xfer, strings)),
			splitGpuCard);
		routeLabel->setWordWrap(true);
		QFont rf = routeLabel->font();
		rf.setBold(true);
		routeLabel->setFont(rf);
		splitGpuTelemetryLayout->addWidget(routeLabel);

		if (!compactMode) {
			auto *metricsWidget = new QWidget(splitGpuCard);
			auto *ml = new QHBoxLayout(metricsWidget);
			ml->setContentsMargins(0, 0, 0, 0);
			ml->setSpacing(8);
			ml->addWidget(MakeMetricTile(
				QString::fromStdString(strings.offloadLatencyLabel),
				QString::fromStdString(GpuStatusViewModel::FormatLatencyMs(xfer->copyLatencyNs)), false,
				metricsWidget));
			ml->addWidget(MakeMetricTile(
				QString::fromStdString(strings.offloadThroughputLabel),
				QString::fromStdString(GpuStatusViewModel::FormatThroughputMbS(xfer->throughputMbS)),
				false, metricsWidget));
			ml->addWidget(MakeMetricTile(QString::fromStdString(strings.offloadDroppedLabel),
						     QString::number(xfer->droppedFrames), xfer->droppedFrames > 0,
						     metricsWidget));
			splitGpuTelemetryLayout->addWidget(metricsWidget);
		}
	}

	SyncOffloadControls(model, strings, plan.showSplitGpuControls && !compactMode);
}

void OBSGpuStatusDialog::SyncOffloadControls(const GpuStatusViewModel::ReportModel &model,
					     const GpuStatusViewModel::Strings &strings, bool showControls)
{
	splitGpuControlsWidget->setVisible(showControls);
	if (!showControls) {
		return;
	}

	updatingOffloadControls = true;
	const auto cfg = GpuStatus::LoadOffloadConfig();
	offloadEnableCheck->setChecked(cfg.enabled || model.crossAdapterTransfer.has_value());

	std::vector<ComboItem> targets{{QString::fromStdString(strings.offloadAutoTarget), QString()}};
	int targetIdx = 0;
	for (const auto *gpu : GpuStatusViewModel::SecondaryGpuCandidates(model)) {
		QString label = QString::fromStdString(gpu->name);
		if (const std::string pill = GpuStatusViewModel::RolePill(gpu->role, strings); !pill.empty()) {
			label += " [" + QString::fromStdString(pill) + "]";
		}
		targets.push_back({label, QString::fromStdString(gpu->id)});
		if (!cfg.targetAdapterId.empty() &&
		    GpuStatusViewModel::EqualsAsciiCaseInsensitive(gpu->id, cfg.targetAdapterId)) {
			targetIdx = static_cast<int>(targets.size()) - 1;
		}
	}
	SyncCombo(offloadTargetCombo, targets, targetIdx);

	const std::vector<ComboItem> policies{
		{QString::fromStdString(strings.offloadPolicyAuto), "auto"},
		{QString::fromStdString(strings.offloadPolicyRaw), "copy_engine_raw"},
		{QString::fromStdString(strings.offloadPolicyYuv), "pre_convert_yuv"},
	};
	const QString savedPolicy = QString::fromStdString(cfg.policy);
	int policyIdx = 0;
	for (size_t i = 0; i < policies.size(); i++) {
		if (policies[i].data == savedPolicy) {
			policyIdx = static_cast<int>(i);
		}
	}
	SyncCombo(offloadPolicyCombo, policies, policyIdx);

	const bool controlsEnabled = offloadEnableCheck->isChecked();
	offloadTargetCombo->setEnabled(controlsEnabled);
	offloadPolicyCombo->setEnabled(controlsEnabled);
	updatingOffloadControls = false;
}

void OBSGpuStatusDialog::OnOffloadConfigChanged()
{
	if (updatingOffloadControls) {
		return;
	}
	GpuStatusViewModel::OffloadConfig cfg;
	cfg.enabled = offloadEnableCheck->isChecked();
	cfg.targetAdapterId = PresentTarget(lastInfo.model, offloadTargetCombo->currentData().toString().toStdString());
	cfg.policy = offloadPolicyCombo->currentData().toString().toStdString();
	if (cfg.policy.empty()) {
		cfg.policy = "auto";
	}
	offloadTargetCombo->setEnabled(cfg.enabled);
	offloadPolicyCombo->setEnabled(cfg.enabled);
	GpuStatus::SaveOffloadConfig(cfg);
}

void OBSGpuStatusDialog::RebuildEngines(const GpuStatusViewModel::ReportModel &model,
					const GpuStatusViewModel::Strings &strings)
{
	ClearLayout(enginesLayout);
	const auto *active = model.ActiveGpu();
	if (!active) {
		return;
	}
	const auto items = GpuStatusViewModel::BuildEngineItems(*active, model.capabilities, strings);
	for (const auto &item : items) {
		auto *row = new QWidget(enginesCard);
		auto *hl = new QHBoxLayout(row);
		hl->setContentsMargins(0, 1, 0, 1);
		hl->setSpacing(8);

		auto *label = new QLabel(QString::fromStdString(item.label), row);
		label->setMinimumWidth(120);
		hl->addWidget(label);

		auto *bar = new QProgressBar(row);
		bar->setRange(0, 100);
		bar->setValue(item.percent);
		bar->setTextVisible(false);
		bar->setFixedHeight(8);
		hl->addWidget(bar, 1);

		auto *pct = new QLabel(QString::number(item.percent) + "%", row);
		pct->setMinimumWidth(40);
		pct->setAlignment(Qt::AlignRight | Qt::AlignVCenter);
		hl->addWidget(pct);

		enginesLayout->addWidget(row);
	}
}

static QWidget *BuildTopConsumerRow(const GpuStatusViewModel::ProcessUsage &proc,
				    const GpuStatusViewModel::Strings &strings, QWidget *parent)
{
	auto *row = new QWidget(parent);
	auto *hl = new QHBoxLayout(row);
	hl->setContentsMargins(0, 1, 0, 1);
	hl->setSpacing(8);

	QString name = QString::fromStdString(proc.name);
	if (proc.isSelf) {
		name += " [" + QString::fromStdString(strings.badgeObs) + "]";
	}
	auto *nameLabel = new QLabel(name, row);
	if (proc.isSelf) {
		QFont f = nameLabel->font();
		f.setBold(true);
		nameLabel->setFont(f);
	}
	hl->addWidget(nameLabel, 1);

	if (const auto vram = proc.vramBytes; vram.has_value()) {
		hl->addWidget(new QLabel(QString::fromStdString(GpuStatusViewModel::FormatBytes(*vram)), row));
	}
	if (const auto pctVal = proc.percent; pctVal.has_value()) {
		auto *pct = new QLabel(QString::number(std::clamp(*pctVal, 0, 100)) + "%", row);
		pct->setMinimumWidth(40);
		pct->setAlignment(Qt::AlignRight | Qt::AlignVCenter);
		hl->addWidget(pct);
	}
	return row;
}

void OBSGpuStatusDialog::RebuildTopConsumers(const GpuStatusViewModel::ReportModel &model,
					     const GpuStatusViewModel::Strings &strings,
					     const GpuStatusViewModel::DialogVisibilityPlan &plan)
{
	ClearLayout(consumersLayout);
	const auto *active = model.ActiveGpu();

	if (plan.showTopProcessRows && active != nullptr) {
		for (const auto &proc : active->topProcesses) {
			consumersLayout->addWidget(BuildTopConsumerRow(proc, strings, consumersCard));
		}
	}

	if (plan.showScopeNotice) {
		const std::string notice = GpuStatusViewModel::ScopeNotice(model.capabilities.scope, strings);
		auto *noteLabel = new QLabel(QString::fromStdString(notice), consumersCard);
		noteLabel->setWordWrap(true);
		consumersLayout->addWidget(noteLabel);
	}
}

void OBSGpuStatusDialog::OnSwitchHelpToggled(bool checked)
{
	switchHelpToggle->setArrowType(checked ? Qt::DownArrow : Qt::RightArrow);
	switchHelpLabel->setVisible(checked);
}

void OBSGpuStatusDialog::OnCopyDiagnostics()
{
	if (QClipboard *cb = QApplication::clipboard()) {
		QString text = lastInfo.summary + "\n";
		text += "Adapter: " + (lastInfo.adapter.isEmpty() ? QString("-") : lastInfo.adapter) + "\n";
		text += "JSON:\n" + QString::fromStdString(lastInfo.json);
		cb->setText(text);
	}
}
