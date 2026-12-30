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

	// What the user should know about the renderer (#8331), hidden without one
	noticeBanner = new QFrame(scrollContent);
	noticeBanner->setObjectName("rendererNoticeBanner");
	noticeBanner->setFrameShape(QFrame::StyledPanel);
	noticeBanner->setStyleSheet("QFrame#rendererNoticeBanner { border: 1px solid #d29922; border-radius: 4px; }");
	auto *noticeLayout = new QVBoxLayout(noticeBanner);
	noticeLayout->setContentsMargins(10, 8, 10, 8);
	noticeLabel = new QLabel(noticeBanner);
	noticeLabel->setWordWrap(true);
	noticeLabel->setTextFormat(Qt::PlainText);
	noticeLayout->addWidget(noticeLabel);
	noticeBanner->setVisible(false);
	contentLayout->addWidget(noticeBanner);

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

	SyncStatusDot(info.state);

	summaryLabel->setText(info.summary.isEmpty() ? info.label : info.summary);
	const QString adapterText = info.adapter.isEmpty() ? QString("-") : info.adapter;
	adapterLabel->setText(TrKey("Basic.StatusBar.GpuStatus.Adapter", "Active adapter:") + " " + adapterText);

	const auto strings = GpuStatus::LocalizedStrings();
	const auto plan = GpuStatusViewModel::ComputeDialogPlan(info.model, strings);

	noticeLabel->setText(info.notice);
	noticeBanner->setVisible(!info.notice.isEmpty());
	idleDgpuBanner->setVisible(plan.showIdleDgpuBanner);
	offloadSaturationBanner->setVisible(plan.showOffloadSaturationBanner);

	systemGpusCard->setVisible(plan.showSystemGpusCard);
	if (plan.showSystemGpusCard) {
		SyncSystemGpus(info.model, strings);
	}

	splitGpuCard->setVisible(plan.showSplitGpuCard);
	if (plan.showSplitGpuCard) {
		SyncSplitGpu(info.model, strings, plan);
	}

	enginesCard->setVisible(plan.showEnginesCard);
	if (plan.showEnginesCard) {
		SyncEngines(info.model, strings);
	}

	consumersCard->setVisible(plan.showTopConsumersCard);
	if (plan.showTopConsumersCard) {
		SyncTopConsumers(info.model, strings, plan);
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

void OBSGpuStatusDialog::SyncStatusDot(GpuStatus::State state)
{
	if (shownState == state) {
		return;
	}
	shownState = state;
	QPixmap dot(14, 14);
	dot.fill(Qt::transparent);
	QPainter p(&dot);
	p.setRenderHint(QPainter::Antialiasing);
	p.setPen(Qt::NoPen);
	p.setBrush(InspectorStateColor(state));
	p.drawEllipse(1, 1, 12, 12);
	p.end();
	statusDotLabel->setPixmap(dot);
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

static void RemoveCardRow(QVBoxLayout *layout, QWidget *widget)
{
	layout->removeWidget(widget);
	widget->hide();
	widget->setParent(nullptr);
	widget->deleteLater();
}

/* Makes the rows of a card show `plans`. A row with an equal key keeps its
 * widgets: this runs once a second (#7456). Where the keys differ, a row is
 * removed or added first, so the rows below it stay. */
static void SyncCardRows(QVBoxLayout *layout, std::vector<GpuStatusCardRow> &rows,
			 const std::vector<GpuStatusCardRowPlan> &plans, QWidget *parent)
{
	const auto remove = [&](size_t i) {
		RemoveCardRow(layout, rows[i].widget);
		rows.erase(rows.begin() + static_cast<std::ptrdiff_t>(i));
	};
	for (size_t i = 0; i < plans.size(); i++) {
		const auto &plan = plans[i];
		const auto differs = [&]() {
			return i < rows.size() && rows[i].key != plan.key;
		};
		while (differs() && rows.size() >= plans.size()) {
			remove(i);
		}
		if (differs() || i == rows.size()) {
			GpuStatusCardRow row = plan.build(parent);
			row.key = plan.key;
			layout->insertWidget(static_cast<int>(i), row.widget);
			rows.insert(rows.begin() + static_cast<std::ptrdiff_t>(i), std::move(row));
		}
		for (size_t n = 0; n < rows[i].labels.size(); n++) {
			rows[i].labels[n]->setText(plan.texts.value(static_cast<qsizetype>(n)));
		}
		if (rows[i].bar) {
			rows[i].bar->setValue(plan.barValue);
		}
	}
	while (rows.size() > plans.size()) {
		remove(rows.size() - 1);
	}
}

static void SetBold(QLabel *label, bool bold)
{
	QFont font = label->font();
	font.setBold(bold);
	label->setFont(font);
}

static QProgressBar *MakePercentBar(QWidget *parent)
{
	auto *bar = new QProgressBar(parent);
	bar->setRange(0, 100);
	bar->setTextVisible(false);
	bar->setFixedHeight(8);
	return bar;
}

static QLabel *MakePercentLabel(QWidget *parent)
{
	auto *pct = new QLabel(parent);
	pct->setMinimumWidth(40);
	pct->setAlignment(Qt::AlignRight | Qt::AlignVCenter);
	return pct;
}

/* What a GPU row shows besides its texts and its bar. */
struct SystemGpuRowShape {
	bool compactMode = false;
	bool bold = false;
	bool hasVram = false;
	QString pill;
	QStringList badges;
};

static GpuStatusCardRow BuildSystemGpuRow(const SystemGpuRowShape &shape, QWidget *parent)
{
	GpuStatusCardRow row;
	row.widget = new QWidget(parent);
	auto *rowLayout = new QVBoxLayout(row.widget);
	rowLayout->setContentsMargins(0, shape.compactMode ? 1 : 3, 0, shape.compactMode ? 1 : 3);
	rowLayout->setSpacing(shape.compactMode ? 2 : 4);

	auto *topLine = new QHBoxLayout();
	topLine->setSpacing(6);
	auto *nameLabel = new QLabel(row.widget);
	SetBold(nameLabel, shape.bold);
	topLine->addWidget(nameLabel);
	if (!shape.pill.isEmpty()) {
		topLine->addWidget(MakeBadgeLabel(shape.pill, false, row.widget));
	}
	for (const QString &badge : shape.badges) {
		topLine->addWidget(MakeBadgeLabel(badge, true, row.widget));
	}
	topLine->addStretch(1);
	auto *pctLabel = new QLabel(row.widget);
	SetBold(pctLabel, true);
	topLine->addWidget(pctLabel);
	rowLayout->addLayout(topLine);
	row.labels = {nameLabel, pctLabel};

	if (!shape.compactMode) {
		row.bar = MakePercentBar(row.widget);
		rowLayout->addWidget(row.bar);
	}
	if (shape.hasVram) {
		row.labels.push_back(new QLabel(row.widget));
		rowLayout->addWidget(row.labels.back());
	}
	return row;
}

static GpuStatusCardRowPlan PlanSystemGpuRow(const GpuStatusViewModel::AdapterSnapshot &gpu,
					     const GpuStatusViewModel::Capabilities &caps, bool splitRoles,
					     bool compactMode, const GpuStatusViewModel::Strings &strings)
{
	SystemGpuRowShape shape;
	shape.compactMode = compactMode;
	shape.bold = gpu.roles.Any();
	shape.pill = QString::fromStdString(GpuStatusViewModel::RolePill(gpu.role, strings));
	for (const auto &badge : GpuStatusViewModel::FormatRoleBadges(gpu.roles, splitRoles, true, strings)) {
		shape.badges << QString::fromStdString(badge);
	}

	GpuStatusCardRowPlan plan;
	plan.barValue = std::clamp(gpu.utilization.value_or(0), 0, 100);
	plan.texts << QString::fromStdString(gpu.name)
		   << (gpu.utilization.has_value() ? QString::number(plan.barValue) + "%" : QString("n/a"));
	if (const auto &vram = gpu.vram; vram.has_value() && !compactMode) {
		if (const auto line = GpuStatusViewModel::FormatVramSummaryLine(*vram, caps, strings, false)) {
			shape.hasVram = true;
			plan.texts << QString::fromStdString(*line);
		}
	}
	plan.key << (compactMode ? "compact" : "full") << (shape.bold ? "bold" : "plain")
		 << (shape.hasVram ? "vram" : "no vram") << shape.pill << shape.badges;
	plan.build = [shape](QWidget *parent) {
		return BuildSystemGpuRow(shape, parent);
	};
	return plan;
}

void OBSGpuStatusDialog::SyncSystemGpus(const GpuStatusViewModel::ReportModel &model,
					const GpuStatusViewModel::Strings &strings)
{
	const bool splitRoles = model.HasSplitPipelineRoles();
	std::vector<GpuStatusCardRowPlan> plans;
	plans.reserve(model.gpus.size());
	for (const auto &gpu : model.gpus) {
		plans.push_back(PlanSystemGpuRow(gpu, model.capabilities, splitRoles, compactMode, strings));
	}
	SyncCardRows(systemGpusLayout, systemGpuRows, plans, systemGpusCard);
}

/* Returns the label of the tile's value. */
static QLabel *AddMetricTile(QHBoxLayout *layout, const QString &title, bool warn, QWidget *parent)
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

	auto *val = new QLabel(tile);
	SetBold(val, true);
	val->setStyleSheet("QLabel { border: none; background: transparent; }");
	vl->addWidget(val);
	layout->addWidget(tile);
	return val;
}

static GpuStatusCardRowPlan PlanOffloadHeader(const GpuStatusViewModel::CrossAdapterTransferSummary &xfer,
					      const GpuStatusViewModel::Strings &strings)
{
	GpuStatusCardRowPlan plan;
	plan.key << "header";
	plan.texts << QString::fromStdString(strings.offloadActiveBadge)
		   << (xfer.transport.empty() ? QString("Async PCIe") : QString::fromStdString(xfer.transport));
	plan.build = [](QWidget *parent) {
		GpuStatusCardRow row;
		row.widget = new QWidget(parent);
		auto *hl = new QHBoxLayout(row.widget);
		hl->setContentsMargins(0, 0, 0, 0);
		hl->setSpacing(6);

		auto *activeBadge = new QLabel(row.widget);
		activeBadge->setStyleSheet("QLabel { padding: 1px 6px; border-radius: 3px; "
					   "background-color: #2ea043; color: #ffffff; font-weight: bold; }");
		hl->addWidget(activeBadge);
		auto *transportBadge = MakeBadgeLabel(QString(), false, row.widget);
		hl->addWidget(transportBadge);
		hl->addStretch(1);
		row.labels = {activeBadge, transportBadge};
		return row;
	};
	return plan;
}

static GpuStatusCardRowPlan PlanOffloadRoute(const QString &route)
{
	GpuStatusCardRowPlan plan;
	plan.key << "route";
	plan.texts << route;
	plan.build = [](QWidget *parent) {
		auto *label = new QLabel(parent);
		label->setWordWrap(true);
		SetBold(label, true);
		GpuStatusCardRow row;
		row.widget = label;
		row.labels = {label};
		return row;
	};
	return plan;
}

static GpuStatusCardRowPlan PlanOffloadMetrics(const GpuStatusViewModel::CrossAdapterTransferSummary &xfer,
					       const GpuStatusViewModel::Strings &strings, double fontSize)
{
	const bool warn = xfer.droppedFrames > 0;
	const QStringList titles{QString::fromStdString(strings.offloadLatencyLabel),
				 QString::fromStdString(strings.offloadThroughputLabel),
				 QString::fromStdString(strings.offloadDroppedLabel)};
	GpuStatusCardRowPlan plan;
	/* The titles have a size of their own, from the font at the time. */
	plan.key << "metrics" << (warn ? "warn" : "ok") << QString::number(fontSize) << titles;
	plan.texts << QString::fromStdString(GpuStatusViewModel::FormatLatencyMs(xfer.copyLatencyNs))
		   << QString::fromStdString(GpuStatusViewModel::FormatThroughputMbS(xfer.throughputMbS))
		   << QString::number(xfer.droppedFrames);
	plan.build = [warn, titles](QWidget *parent) {
		GpuStatusCardRow row;
		row.widget = new QWidget(parent);
		auto *ml = new QHBoxLayout(row.widget);
		ml->setContentsMargins(0, 0, 0, 0);
		ml->setSpacing(8);
		row.labels = {AddMetricTile(ml, titles[0], false, row.widget),
			      AddMetricTile(ml, titles[1], false, row.widget),
			      AddMetricTile(ml, titles[2], warn, row.widget)};
		return row;
	};
	return plan;
}

void OBSGpuStatusDialog::SyncSplitGpu(const GpuStatusViewModel::ReportModel &model,
				      const GpuStatusViewModel::Strings &strings,
				      const GpuStatusViewModel::DialogVisibilityPlan &plan)
{
	std::vector<GpuStatusCardRowPlan> plans;
	if (const auto &xfer = model.crossAdapterTransfer; xfer.has_value()) {
		plans.push_back(PlanOffloadHeader(*xfer, strings));
		plans.push_back(PlanOffloadRoute(
			QString::fromStdString(GpuStatusViewModel::FormatOffloadRouteLabel(model, *xfer, strings))));
		if (!compactMode) {
			plans.push_back(PlanOffloadMetrics(*xfer, strings, splitGpuCard->font().pointSizeF()));
		}
	}
	SyncCardRows(splitGpuTelemetryLayout, splitGpuRows, plans, splitGpuCard);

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

static GpuStatusCardRowPlan PlanEngineRow(const GpuStatusViewModel::EngineDisplayItem &item)
{
	GpuStatusCardRowPlan plan;
	plan.texts << QString::fromStdString(item.label) << QString::number(item.percent) + "%";
	plan.barValue = item.percent;
	plan.build = [](QWidget *parent) {
		GpuStatusCardRow row;
		row.widget = new QWidget(parent);
		auto *hl = new QHBoxLayout(row.widget);
		hl->setContentsMargins(0, 1, 0, 1);
		hl->setSpacing(8);

		auto *label = new QLabel(row.widget);
		label->setMinimumWidth(120);
		hl->addWidget(label);
		row.bar = MakePercentBar(row.widget);
		hl->addWidget(row.bar, 1);
		auto *pct = MakePercentLabel(row.widget);
		hl->addWidget(pct);
		row.labels = {label, pct};
		return row;
	};
	return plan;
}

void OBSGpuStatusDialog::SyncEngines(const GpuStatusViewModel::ReportModel &model,
				     const GpuStatusViewModel::Strings &strings)
{
	std::vector<GpuStatusCardRowPlan> plans;
	if (const auto *active = model.ActiveGpu()) {
		for (const auto &item : GpuStatusViewModel::BuildEngineItems(*active, model.capabilities, strings)) {
			plans.push_back(PlanEngineRow(item));
		}
	}
	SyncCardRows(enginesLayout, engineRows, plans, enginesCard);
}

static GpuStatusCardRowPlan PlanTopConsumerRow(const GpuStatusViewModel::ProcessUsage &proc,
					       const GpuStatusViewModel::Strings &strings)
{
	const bool isSelf = proc.isSelf;
	const bool hasVram = proc.vramBytes.has_value();
	const bool hasPercent = proc.percent.has_value();

	GpuStatusCardRowPlan plan;
	plan.key << "process" << (isSelf ? "self" : "other") << (hasVram ? "vram" : "no vram")
		 << (hasPercent ? "percent" : "no percent");
	QString name = QString::fromStdString(proc.name);
	if (isSelf) {
		name += " [" + QString::fromStdString(strings.badgeObs) + "]";
	}
	plan.texts << name;
	if (hasVram) {
		plan.texts << QString::fromStdString(GpuStatusViewModel::FormatBytes(*proc.vramBytes));
	}
	if (hasPercent) {
		plan.texts << QString::number(std::clamp(*proc.percent, 0, 100)) + "%";
	}
	plan.build = [isSelf, hasVram, hasPercent](QWidget *parent) {
		GpuStatusCardRow row;
		row.widget = new QWidget(parent);
		auto *hl = new QHBoxLayout(row.widget);
		hl->setContentsMargins(0, 1, 0, 1);
		hl->setSpacing(8);

		auto *nameLabel = new QLabel(row.widget);
		if (isSelf) {
			SetBold(nameLabel, true);
		}
		hl->addWidget(nameLabel, 1);
		row.labels.push_back(nameLabel);
		if (hasVram) {
			row.labels.push_back(new QLabel(row.widget));
			hl->addWidget(row.labels.back());
		}
		if (hasPercent) {
			row.labels.push_back(MakePercentLabel(row.widget));
			hl->addWidget(row.labels.back());
		}
		return row;
	};
	return plan;
}

static GpuStatusCardRowPlan PlanScopeNotice(const QString &notice)
{
	GpuStatusCardRowPlan plan;
	plan.key << "notice";
	plan.texts << notice;
	plan.build = [](QWidget *parent) {
		auto *label = new QLabel(parent);
		label->setWordWrap(true);
		GpuStatusCardRow row;
		row.widget = label;
		row.labels = {label};
		return row;
	};
	return plan;
}

void OBSGpuStatusDialog::SyncTopConsumers(const GpuStatusViewModel::ReportModel &model,
					  const GpuStatusViewModel::Strings &strings,
					  const GpuStatusViewModel::DialogVisibilityPlan &plan)
{
	std::vector<GpuStatusCardRowPlan> plans;
	const auto *active = model.ActiveGpu();
	if (plan.showTopProcessRows && active != nullptr) {
		for (const auto &proc : active->topProcesses) {
			plans.push_back(PlanTopConsumerRow(proc, strings));
		}
	}
	if (plan.showScopeNotice) {
		plans.push_back(PlanScopeNotice(
			QString::fromStdString(GpuStatusViewModel::ScopeNotice(model.capabilities.scope, strings))));
	}
	SyncCardRows(consumersLayout, consumerRows, plans, consumersCard);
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
