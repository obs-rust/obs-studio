#pragma once

#include <utility/GpuFlameGraphLayout.hpp>

#include <QPointer>
#include <QWidget>

#include <functional>
#include <optional>
#include <string>
#include <vector>

class QCheckBox;
class QLabel;
class QPushButton;
class QTimer;

/* Standalone, decoupled custom-QPainter Live GPU Flame Graph widget (#6902 / #6893).
 *
 * No Qt6::Charts dependency and zero platform #ifdef branches. Live GPU pass
 * timing activates strictly iff (expanded && hostShown && !paused &&
 * gpuPassTimersSupported) via a ref-counted consumer acquired/released through
 * Backend callbacks (defaulting to libobs' source_profiler_live_gpu_* procs). */
class GpuFlameGraphWidget : public QWidget {
	Q_OBJECT

public:
	struct Backend {
		std::function<int()> acquire;
		std::function<int()> release;
		std::function<std::string()> fetchTreeJson;
	};

	explicit GpuFlameGraphWidget(QWidget *parent = nullptr, Backend backend = {});
	~GpuFlameGraphWidget() override;

	void SetExpanded(bool expanded);
	void SetHostShown(bool shown);
	void SetGpuPassTimersSupported(bool supported);
	void SetExternalGpuPercent(std::optional<double> externalPercent);

	void UpdateSnapshotFromJson(const std::string &json);
	void UpdateSnapshot(GpuFlameGraphLayout::FlameSnapshot snapshot);

	bool IsLiveProfilerAcquired() const { return consumerAcquired; }
	bool IsPollTimerActive() const;
	bool IsPaused() const { return paused; }
	bool IsEmaEnabled() const { return useEma; }
	bool IsZoomed() const { return !zoomPath.empty(); }
	QString NoticeText() const;

	static GpuFlameGraphLayout::FlameSnapshot ParseSnapshotJson(const std::string &json);

protected:
	void hideEvent(QHideEvent *event) override;

private slots:
	void OnPollTick();
	void OnPauseToggled();
	void OnEmaToggled(bool checked);
	void OnBudgetToggled(bool checked);
	void OnResetZoom();

private:
	class FlameCanvas;
	class TextPanel;

	void ReconcileLiveState();
	void RefreshNotice();
	void RebuildLayout();
	QString HeadlineText() const;
	QString TopPassesHtml() const;

	static constexpr size_t kTopPassRows = 8;

	Backend backend;
	bool expanded = false;
	bool hostShown = false;
	bool paused = false;
	bool useEma = true;
	GpuFlameGraphLayout::ScaleMode scaleMode = GpuFlameGraphLayout::ScaleMode::FitWork;
	bool gpuPassTimersSupported = true;
	bool consumerAcquired = false;

	std::optional<double> externalGpuPercent;
	/* A new percentage waits for the next RebuildLayout(). */
	bool externalGpuPercentPending = false;
	std::string lastJson;
	GpuFlameGraphLayout::FlameSnapshot snapshot;
	GpuFlameGraphLayout::LayoutResult layout;
	std::vector<int> zoomPath;

	QPointer<QTimer> pollTimer;
	QPushButton *pauseButton = nullptr;
	QCheckBox *emaCheckbox = nullptr;
	QCheckBox *budgetCheckbox = nullptr;
	QPushButton *resetZoomButton = nullptr;
	QLabel *noticeLabel = nullptr;
	QLabel *hoverReadoutLabel = nullptr;
	TextPanel *headline = nullptr;
	TextPanel *topPasses = nullptr;
	FlameCanvas *canvas = nullptr;
};
