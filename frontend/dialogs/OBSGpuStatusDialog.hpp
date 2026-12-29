#pragma once

#include <utility/GpuStatus.hpp>

#include <QDialog>
#include <QPointer>
#include <QStringList>

#include <functional>
#include <optional>
#include <vector>

class QCheckBox;
class QComboBox;
class QFrame;
class QLabel;
class QPlainTextEdit;
class QProgressBar;
class QPushButton;
class QScrollArea;
class QTimer;
class QToolButton;
class QVBoxLayout;

namespace idian {
class CollapsibleGroup;
}

class GpuFlameGraphWidget;

/* A row in a card of the dialog. A refresh sets the texts and the bar, and
 * keeps the widgets while `key`, all else that the row shows, is the same. */
struct GpuStatusCardRow {
	QStringList key;
	QWidget *widget = nullptr;
	std::vector<QLabel *> labels;
	QProgressBar *bar = nullptr;
};

/* What a refresh wants a row to show. `build` makes the widgets of the row,
 * with a label for each of `texts`. */
struct GpuStatusCardRowPlan {
	QStringList key;
	QStringList texts;
	int barValue = 0;
	std::function<GpuStatusCardRow(QWidget *parent)> build;
};

/* Single-instance, non-modal, resizable Multi-GPU Inspector dialog (#6901 / #6893).
 *
 * All platform differences are driven strictly from GpuStatusViewModel::Capabilities
 * (zero OS #ifdef branches). Its 1 Hz refresh timer is gated strictly on explicit
 * showEvent/hideEvent booleans (never isVisible(), per #6578) and stops cleanly on
 * minimize, hide, close, and destruction. */
class OBSGpuStatusDialog : public QDialog {
	Q_OBJECT

public:
	using QueryFn = std::function<GpuStatus::Info()>;

	explicit OBSGpuStatusDialog(QWidget *parent = nullptr, QueryFn queryFn = nullptr);
	~OBSGpuStatusDialog() override;

	void Refresh(const GpuStatus::Info &info);
	void RefreshNow();

	/* Compacts the upper GPU list when the live flame graph expands (Step 7). */
	void SetCompactMode(bool compact);
	bool IsCompactMode() const { return compactMode; }

	/* Mounts Step 7's standalone GpuFlameGraphWidget inside the default-collapsed
	 * idian::CollapsibleGroup slot. */
	void SetFlameGraphWidget(QWidget *widget);
	idian::CollapsibleGroup *FlameGraphGroup() const { return flameGraphGroup; }
	GpuFlameGraphWidget *FlameGraph() const;

	bool IsRefreshTimerActive() const;
	bool IsDialogShown() const { return dialogShown; }
	bool IsIdleDgpuBannerVisible() const;
	bool IsOffloadSaturationBannerVisible() const;
	bool IsSystemGpusCardVisible() const;
	bool IsSplitGpuCardVisible() const;
	bool IsSplitGpuControlsVisible() const;
	bool IsEnginesCardVisible() const;
	bool IsTopConsumersCardVisible() const;

protected:
	void showEvent(QShowEvent *event) override;
	void hideEvent(QHideEvent *event) override;
	void closeEvent(QCloseEvent *event) override;

private slots:
	void OnRefreshTick();
	void OnCopyDiagnostics();
	void OnSwitchHelpToggled(bool checked);
	void OnOffloadConfigChanged();

private:
	void ApplyRefreshTimer(bool shown);
	void SyncSystemGpus(const GpuStatusViewModel::ReportModel &model, const GpuStatusViewModel::Strings &strings);
	void SyncSplitGpu(const GpuStatusViewModel::ReportModel &model, const GpuStatusViewModel::Strings &strings,
			  const GpuStatusViewModel::DialogVisibilityPlan &plan);
	void SyncOffloadControls(const GpuStatusViewModel::ReportModel &model,
				 const GpuStatusViewModel::Strings &strings, bool showControls);
	void SyncEngines(const GpuStatusViewModel::ReportModel &model, const GpuStatusViewModel::Strings &strings);
	void SyncTopConsumers(const GpuStatusViewModel::ReportModel &model, const GpuStatusViewModel::Strings &strings,
			      const GpuStatusViewModel::DialogVisibilityPlan &plan);
	void SyncStatusDot(GpuStatus::State state);
	void SyncLog(const QStringList &lines, bool visible);

	QueryFn queryFn;
	GpuStatus::Info lastInfo;
	bool dialogShown = false;
	bool compactMode = false;
	bool updatingOffloadControls = false;

	QPointer<QTimer> refreshTimer;

	QLabel *statusDotLabel = nullptr;
	std::optional<GpuStatus::State> shownState;
	QLabel *summaryLabel = nullptr;
	QLabel *adapterLabel = nullptr;

	QFrame *noticeBanner = nullptr;
	QLabel *noticeLabel = nullptr;
	QFrame *idleDgpuBanner = nullptr;
	QLabel *idleDgpuLabel = nullptr;
	QToolButton *switchHelpToggle = nullptr;
	QLabel *switchHelpLabel = nullptr;

	QFrame *offloadSaturationBanner = nullptr;
	QLabel *offloadSaturationLabel = nullptr;

	QFrame *systemGpusCard = nullptr;
	QVBoxLayout *systemGpusLayout = nullptr;
	std::vector<GpuStatusCardRow> systemGpuRows;

	QFrame *splitGpuCard = nullptr;
	QVBoxLayout *splitGpuTelemetryLayout = nullptr;
	std::vector<GpuStatusCardRow> splitGpuRows;
	QWidget *splitGpuControlsWidget = nullptr;
	QCheckBox *offloadEnableCheck = nullptr;
	QComboBox *offloadTargetCombo = nullptr;
	QComboBox *offloadPolicyCombo = nullptr;

	QFrame *enginesCard = nullptr;
	QVBoxLayout *enginesLayout = nullptr;
	std::vector<GpuStatusCardRow> engineRows;

	QFrame *consumersCard = nullptr;
	QVBoxLayout *consumersLayout = nullptr;
	std::vector<GpuStatusCardRow> consumerRows;

	idian::CollapsibleGroup *flameGraphGroup = nullptr;
	QWidget *flameGraphPlaceholder = nullptr;
	QPointer<GpuFlameGraphWidget> flameGraph;
	QPointer<QWidget> flameGraphWidget;

	QFrame *causesCard = nullptr;
	QLabel *causesBodyLabel = nullptr;

	QFrame *logCard = nullptr;
	QPlainTextEdit *logTextEdit = nullptr;
	QString shownLog;

	QPushButton *copyDiagnosticsButton = nullptr;
	QPushButton *closeButton = nullptr;
};
