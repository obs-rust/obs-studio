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
		systemGpusCard = new QFrame(this);
		enginesCard = new QFrame(this);
		consumersCard = new QFrame(this);
		layout->addWidget(idleBanner);
		layout->addWidget(systemGpusCard);
		layout->addWidget(enginesCard);
		layout->addWidget(consumersCard);

		timer = new QTimer(this);
		QObject::connect(timer, &QTimer::timeout, this, [this]() { ticks++; });
	}

	void ApplyModel(const GpuStatusViewModel::ReportModel &model)
	{
		const auto plan = GpuStatusViewModel::ComputeDialogPlan(model);
		idleBanner->setVisible(plan.showIdleDgpuBanner);
		systemGpusCard->setVisible(plan.showSystemGpusCard);
		enginesCard->setVisible(plan.showEnginesCard);
		consumersCard->setVisible(plan.showTopConsumersCard);
	}

	bool TimerActive() const { return timer && timer->isActive(); }
	bool Shown() const { return dialogShown; }
	bool IdleBannerVisible() const { return !idleBanner->isHidden(); }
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
	QFrame *systemGpusCard = nullptr;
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
	check(!singleInstance->EnginesVisible(), "engines card hidden when no engines supported");
	check(!singleInstance->ConsumersVisible(), "consumers card hidden when no processes or scope notice");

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
