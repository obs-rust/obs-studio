/* Qt offscreen widget test for Step 7 (#6902 / #6893):
 * Verifies default-collapsed live GPU profiler consumer == 0 on dialog open,
 * acquires on expand while shown, releases immediately on collapse / hideEvent
 * (minimize) / pause / closeEvent / destructor, and handles missing
 * gpu_pass_timers capability gracefully. */

#include "../utility/GpuFlameGraphLayout.hpp"

#include <QApplication>
#include <QCloseEvent>
#include <QDialog>
#include <QHideEvent>
#include <QPointer>
#include <QShowEvent>
#include <QTimer>
#include <QVBoxLayout>

#include <cstdio>
#include <functional>

static int failures;

static void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

/* Minimal Qt offscreen harness mirroring GpuFlameGraphWidget's ref-counted
 * acquire/release + poll timer + dialog showEvent/hideEvent/closeEvent flow. */
class FlameGraphLifecycleHarness : public QDialog {
public:
	FlameGraphLifecycleHarness(std::function<int()> acquireFn, std::function<int()> releaseFn,
				   QWidget *parent = nullptr)
		: QDialog(parent),
		  acquire(std::move(acquireFn)),
		  release(std::move(releaseFn))
	{
		setModal(false);
		setAttribute(Qt::WA_DeleteOnClose);
		pollTimer = new QTimer(this);
	}

	~FlameGraphLifecycleHarness() override
	{
		if (pollTimer) {
			pollTimer->stop();
		}
		if (consumerAcquired) {
			consumerAcquired = false;
			release();
		}
	}

	void SetExpanded(bool e)
	{
		expanded = e;
		Reconcile();
	}

	void SetPaused(bool p)
	{
		paused = p;
		Reconcile();
	}

	void SetGpuPassTimersSupported(bool supported)
	{
		gpuPassTimersSupported = supported;
		Reconcile();
	}

	bool IsExpanded() const { return expanded; }
	bool IsConsumerAcquired() const { return consumerAcquired; }
	bool IsPollTimerActive() const { return pollTimer && pollTimer->isActive(); }

protected:
	void showEvent(QShowEvent *event) override
	{
		QDialog::showEvent(event);
		shown = true;
		Reconcile();
	}

	void hideEvent(QHideEvent *event) override
	{
		QDialog::hideEvent(event);
		shown = false;
		Reconcile();
	}

	void closeEvent(QCloseEvent *event) override
	{
		shown = false;
		Reconcile();
		QDialog::closeEvent(event);
	}

private:
	void Reconcile()
	{
		const bool active = GpuFlameGraphLayout::ShouldActivateLiveProfiler(expanded, shown, paused,
										    gpuPassTimersSupported);
		if (active && !consumerAcquired) {
			consumerAcquired = true;
			acquire();
		} else if (!active && consumerAcquired) {
			consumerAcquired = false;
			release();
		}
		const int interval = GpuFlameGraphLayout::PollIntervalMs(active);
		if (interval == 0) {
			pollTimer->stop();
		} else if (!pollTimer->isActive()) {
			pollTimer->start(interval);
		}
	}

	std::function<int()> acquire;
	std::function<int()> release;
	bool expanded = false;
	bool shown = false;
	bool paused = false;
	bool gpuPassTimersSupported = true;
	bool consumerAcquired = false;
	QTimer *pollTimer = nullptr;
};

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	int liveConsumers = 0;
	auto acquire = [&]() {
		return ++liveConsumers;
	};
	auto release = [&]() {
		if (liveConsumers > 0) {
			--liveConsumers;
		}
		return liveConsumers;
	};

	QPointer<FlameGraphLifecycleHarness> dlg = new FlameGraphLifecycleHarness(acquire, release);
	dlg->show();
	QApplication::processEvents();

	// 1. Default-collapsed on dialog open: live consumer count MUST be 0.
	check(!dlg->IsExpanded(), "flame graph starts collapsed by default");
	check(liveConsumers == 0, "default-collapsed keeps live consumer count at 0");
	check(!dlg->IsPollTimerActive(), "default-collapsed keeps poll timer stopped");

	// 2. Expanding while shown acquires live consumer and starts 100ms poll timer.
	dlg->SetExpanded(true);
	check(liveConsumers == 1, "expanding while shown acquires live consumer");
	check(dlg->IsConsumerAcquired() && dlg->IsPollTimerActive(), "poll timer active while expanded and shown");

	// 3. Collapsing immediately releases live consumer and stops poll timer.
	dlg->SetExpanded(false);
	check(liveConsumers == 0, "collapsing releases live consumer immediately");
	check(!dlg->IsConsumerAcquired() && !dlg->IsPollTimerActive(), "collapsing stops poll timer");

	// 4. Expanding then minimizing (hideEvent) releases live consumer immediately.
	dlg->SetExpanded(true);
	check(liveConsumers == 1, "re-expanding acquires live consumer");
	QHideEvent hideEv;
	QApplication::sendEvent(dlg.data(), &hideEv);
	check(liveConsumers == 0, "hideEvent (minimize) releases live consumer immediately");
	check(!dlg->IsPollTimerActive(), "hideEvent stops poll timer immediately");

	// 5. Re-showing re-acquires while expanded; Pause releases; Resume re-acquires.
	QShowEvent showEv;
	QApplication::sendEvent(dlg.data(), &showEv);
	check(liveConsumers == 1, "showEvent re-acquires when expanded");
	dlg->SetPaused(true);
	check(liveConsumers == 0 && !dlg->IsPollTimerActive(), "Pause releases live consumer and stops timer");
	dlg->SetPaused(false);
	check(liveConsumers == 1 && dlg->IsPollTimerActive(), "Resume re-acquires live consumer");

	// 6. Unsupported gpu_pass_timers capability keeps live consumer at 0.
	dlg->SetGpuPassTimersSupported(false);
	check(liveConsumers == 0 && !dlg->IsPollTimerActive(),
	      "missing gpu_pass_timers capability keeps consumer at 0");
	dlg->SetGpuPassTimersSupported(true);
	check(liveConsumers == 1, "restoring gpu_pass_timers re-acquires");

	// 7. Closing deletes dialog via WA_DeleteOnClose and leaves liveConsumers == 0.
	dlg->close();
	QApplication::processEvents();
	check(dlg.isNull(), "WA_DeleteOnClose destroys dialog on close");
	check(liveConsumers == 0, "close releases live consumer with zero leak");

	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_gpu_flame_graph_widget: ok");
	return 0;
}
