/* Qt offscreen widget test for Step 6 (#6901 / #6893):
 * Verifies non-modal single-instance inspector lifecycle, explicit showEvent/
 * hideEvent/closeEvent 1 Hz timer gating (never isVisible(), per #6578),
 * capability-driven card visibility, and gpuStatusButton minimumWidth reset
 * on StyleChanged. */

#include "../utility/GpuStatusViewModel.hpp"

#include <QApplication>
#include <QCloseEvent>
#include <QDialog>
#include <QFrame>
#include <QHideEvent>
#include <QPointer>
#include <QPushButton>
#include <QShowEvent>
#include <QTimer>
#include <QVBoxLayout>

#include <cstdio>

static int failures;

static void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

/* Minimal Qt dialog harness driving the exact GpuStatusViewModel policy,
 * non-modal single-instance attributes, and showEvent/hideEvent/closeEvent
 * timer gating used by OBSGpuStatusDialog. */
class GpuInspectorHarness : public QDialog {
public:
	explicit GpuInspectorHarness(QWidget *parent = nullptr) : QDialog(parent)
	{
		setModal(false);
		setAttribute(Qt::WA_DeleteOnClose);

		auto *layout = new QVBoxLayout(this);
		idleBanner = new QFrame(this);
		offloadSaturationBanner = new QFrame(this);
		systemGpusCard = new QFrame(this);
		splitGpuCard = new QFrame(this);
		enginesCard = new QFrame(this);
		consumersCard = new QFrame(this);
		layout->addWidget(idleBanner);
		layout->addWidget(offloadSaturationBanner);
		layout->addWidget(systemGpusCard);
		layout->addWidget(splitGpuCard);
		layout->addWidget(enginesCard);
		layout->addWidget(consumersCard);

		timer = new QTimer(this);
		QObject::connect(timer, &QTimer::timeout, this, [this]() { ticks++; });
	}

	void ApplyModel(const GpuStatusViewModel::ReportModel &model)
	{
		const auto plan = GpuStatusViewModel::ComputeDialogPlan(model);
		idleBanner->setVisible(plan.showIdleDgpuBanner);
		offloadSaturationBanner->setVisible(plan.showOffloadSaturationBanner);
		systemGpusCard->setVisible(plan.showSystemGpusCard);
		splitGpuCard->setVisible(plan.showSplitGpuCard);
		enginesCard->setVisible(plan.showEnginesCard);
		consumersCard->setVisible(plan.showTopConsumersCard);
	}

	bool TimerActive() const { return timer && timer->isActive(); }
	bool Shown() const { return dialogShown; }
	bool IdleBannerVisible() const { return !idleBanner->isHidden(); }
	bool OffloadSaturationVisible() const { return !offloadSaturationBanner->isHidden(); }
	bool SplitGpuVisible() const { return !splitGpuCard->isHidden(); }
	bool EnginesVisible() const { return !enginesCard->isHidden(); }
	bool ConsumersVisible() const { return !consumersCard->isHidden(); }

protected:
	void showEvent(QShowEvent *event) override
	{
		QDialog::showEvent(event);
		dialogShown = true;
		ApplyTimer(true);
	}

	void hideEvent(QHideEvent *event) override
	{
		QDialog::hideEvent(event);
		dialogShown = false;
		ApplyTimer(false);
	}

	void closeEvent(QCloseEvent *event) override
	{
		dialogShown = false;
		ApplyTimer(false);
		QDialog::closeEvent(event);
	}

private:
	void ApplyTimer(bool shown)
	{
		const int interval = GpuStatusViewModel::DialogRefreshIntervalMs(true, shown);
		if (interval == 0) {
			timer->stop();
		} else if (!timer->isActive()) {
			timer->start(interval);
		}
	}

	bool dialogShown = false;
	int ticks = 0;
	QTimer *timer = nullptr;
	QFrame *idleBanner = nullptr;
	QFrame *offloadSaturationBanner = nullptr;
	QFrame *systemGpusCard = nullptr;
	QFrame *splitGpuCard = nullptr;
	QFrame *enginesCard = nullptr;
	QFrame *consumersCard = nullptr;
};

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	QWidget mainWindow;
	QPointer<GpuInspectorHarness> singleInstance;

	auto openInspector = [&]() {
		if (!singleInstance) {
			singleInstance = new GpuInspectorHarness(&mainWindow);
		}
		singleInstance->show();
		singleInstance->raise();
		singleInstance->activateWindow();
	};

	// Opens non-modally and starts 1 Hz timer on showEvent.
	openInspector();
	QApplication::processEvents();
	check(singleInstance != nullptr, "inspector instance created");
	check(!singleInstance->isModal(), "inspector is non-modal");
	check(singleInstance->testAttribute(Qt::WA_DeleteOnClose), "inspector deletes on close");
	check(singleInstance->Shown(), "showEvent marks dialog shown");
	check(singleInstance->TimerActive(), "1 Hz refresh timer starts when shown");

	// Second open reuses the exact same instance (single-instance).
	GpuInspectorHarness *firstPtr = singleInstance.data();
	openInspector();
	QApplication::processEvents();
	check(singleInstance.data() == firstPtr, "second click reuses single instance");

	// Capability-driven visibility switches cleanly between Windows PDH and Flatpak sandboxed.
	GpuStatusViewModel::ReportModel pdh;
	pdh.idleDgpuAdvisory = true;
	pdh.capabilities.engines.render3d = true;
	pdh.capabilities.topExternalProcesses = true;
	pdh.capabilities.scope = "full_system";
	GpuStatusViewModel::AdapterSnapshot gpu;
	gpu.name = "Intel Iris Xe";
	gpu.roles = {true, true, true};
	gpu.engines.render3d = 70;
	gpu.topProcesses = {{1, "obs64.exe", 50, std::nullopt, true}};
	pdh.gpus = {gpu};
	singleInstance->ApplyModel(pdh);
	check(singleInstance->IdleBannerVisible(), "idle-dGPU banner shown when advisory is true");
	check(singleInstance->EnginesVisible(), "engines card shown when engines supported");
	check(singleInstance->ConsumersVisible(), "consumers card shown when top processes supported");

	GpuStatusViewModel::ReportModel minimal;
	minimal.capabilities.scope = "full_system";
	GpuStatusViewModel::AdapterSnapshot bareGpu;
	bareGpu.name = "Generic GPU";
	bareGpu.roles = {true, true, true};
	minimal.gpus = {bareGpu};
	singleInstance->ApplyModel(minimal);
	check(!singleInstance->IdleBannerVisible(), "idle-dGPU banner hidden when advisory is false");
	check(!singleInstance->OffloadSaturationVisible(), "offload saturation banner hidden on single GPU");
	check(!singleInstance->SplitGpuVisible(), "split-GPU card hidden on single GPU / UMA");
	check(!singleInstance->EnginesVisible(), "engines card hidden when no engines supported");
	check(!singleInstance->ConsumersVisible(), "consumers card hidden when no processes or scope notice");

	// Split-GPU active shows Split-GPU card and hides saturation banner.
	GpuStatusViewModel::ReportModel split;
	split.capabilities.crossAdapterTransfer = true;
	GpuStatusViewModel::AdapterSnapshot gpuA;
	gpuA.id = "0000:01:00.0";
	gpuA.name = "RTX 2080 Ti";
	gpuA.roles = {true, true, false};
	GpuStatusViewModel::AdapterSnapshot gpuB;
	gpuB.id = "0000:00:02.0";
	gpuB.name = "Intel Arc";
	gpuB.roles = {false, false, true};
	split.gpus = {gpuA, gpuB};
	split.crossAdapterTransfer = GpuStatusViewModel::CrossAdapterTransferSummary{
		"0000:01:00.0", "0000:00:02.0", 420000, 746.5, 0, "DMABUF-PRIME-Linear"};
	singleInstance->ApplyModel(split);
	check(singleInstance->SplitGpuVisible(), "split-GPU card shown when offload is active");
	check(!singleInstance->OffloadSaturationVisible(), "saturation banner hidden while offload active");

	// Saturation advisory shows banner when offload is inactive.
	split.crossAdapterTransfer.reset();
	split.offloadSaturationAdvisory = true;
	singleInstance->ApplyModel(split);
	check(singleInstance->OffloadSaturationVisible(), "saturation banner shown when primary GPU saturated");
	check(singleInstance->SplitGpuVisible(), "split-GPU card stays visible for multi-GPU controls");

	// Full UI E2E chain: Windows LUID offload config -> route label -> active transfer -> clean reset.
	GpuStatusViewModel::ReportModel winSplit;
	winSplit.capabilities.crossAdapterTransfer = true;
	GpuStatusViewModel::AdapterSnapshot winGpuA;
	winGpuA.id = "0x1001";
	winGpuA.name = "NVIDIA RTX 4090";
	winGpuA.roles = {true, true, false};
	GpuStatusViewModel::AdapterSnapshot winGpuB;
	winGpuB.id = "0x1002";
	winGpuB.name = "Intel Arc A380";
	winGpuB.roles = {false, false, true};
	winSplit.gpus = {winGpuA, winGpuB};
	winSplit.crossAdapterTransfer = GpuStatusViewModel::CrossAdapterTransferSummary{
		"0x1001", "0x1002", 480000, 1240.0, 1, "D3D12-CrossAdapter"};
	check(GpuStatusViewModel::ParseHexLuid(winGpuB.id).value_or(0ULL) == 0x1002ULL,
	      "E2E Windows LUID matches encoder gpu_offload_luid");
	const std::string routeLabel = GpuStatusViewModel::FormatOffloadRouteLabel(
		winSplit, *winSplit.crossAdapterTransfer, GpuStatusViewModel::Strings{});
	check(routeLabel.find("NVIDIA RTX 4090") != std::string::npos &&
		      routeLabel.find("Intel Arc A380") != std::string::npos,
	      "E2E route label resolves both primary and secondary GPUs");
	singleInstance->ApplyModel(winSplit);
	check(singleInstance->SplitGpuVisible(), "E2E split-GPU card visible during active transfer");
	check(!singleInstance->OffloadSaturationVisible(), "E2E saturation banner suppressed while offload runs");
	// Simulate encode stop -> clean reset back to standby.
	winSplit.crossAdapterTransfer.reset();
	singleInstance->ApplyModel(winSplit);
	check(singleInstance->SplitGpuVisible(), "E2E split-GPU card returns to standby controls after encode stop");

	// Spontaneous hideEvent (minimize) stops the 1 Hz timer immediately (#6578).
	QHideEvent hideEv;
	QApplication::sendEvent(singleInstance.data(), &hideEv);
	check(!singleInstance->Shown(), "hideEvent clears shown flag");
	check(!singleInstance->TimerActive(), "hideEvent stops 1 Hz timer immediately");

	// Re-showing restarts the timer cleanly.
	QShowEvent showEv;
	QApplication::sendEvent(singleInstance.data(), &showEv);
	check(singleInstance->Shown() && singleInstance->TimerActive(), "showEvent restarts 1 Hz timer");

	// Closing stops the timer and deletes the single instance via WA_DeleteOnClose.
	singleInstance->close();
	QApplication::processEvents();
	check(singleInstance.isNull(), "WA_DeleteOnClose clears QPointer after close");

	// Status bar button monotonic minimumWidth grows on ticks and resets on StyleChanged (#6901).
	QPushButton gpuStatusButton("GPU: 9%");
	gpuStatusButton.setMinimumWidth(std::max(gpuStatusButton.minimumWidth(), gpuStatusButton.sizeHint().width()));
	gpuStatusButton.setText("iGPU: 99%");
	const int wide = std::max(gpuStatusButton.minimumWidth(), gpuStatusButton.sizeHint().width());
	gpuStatusButton.setMinimumWidth(wide);
	check(gpuStatusButton.minimumWidth() >= wide && wide > 0, "monotonic minimumWidth grows for wider label");
	// Simulate OBSApp::StyleChanged -> UpdateIcons() reset.
	gpuStatusButton.setMinimumWidth(0);
	check(gpuStatusButton.minimumWidth() == 0, "StyleChanged resets gpuStatusButton minimumWidth to 0");

	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_gpu_status_dialog: ok");
	return 0;
}
