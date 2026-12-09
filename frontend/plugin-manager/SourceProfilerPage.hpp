#pragma once

#include <QPointer>
#include <QWidget>

#include <cstdint>
#include <map>
#include <string>

class QCheckBox;
class QComboBox;
class QLabel;
class QPushButton;
class QTimer;
class QTreeWidget;

struct SourceProfilerResults;
struct SourceProfilerStatus;
struct calldata;

namespace OBS {

/* Plugin Manager -> Performance (#5952): starts, stops and shows source
 * profiler runs through the global procs of docs/source-profiler.md. The
 * runs and their results stay in libobs, so a run that MCP or obs-websocket
 * started shows here too. */
class SourceProfilerPage : public QWidget {
	Q_OBJECT

public:
	/* displayNames maps a module_name to the Plugin Manager's name for it. */
	SourceProfilerPage(std::map<std::string, std::string> displayNames, QWidget *parent = nullptr);
	~SourceProfilerPage() override;

protected:
	void showEvent(QShowEvent *event) override;
	void hideEvent(QHideEvent *event) override;

private slots:
	void refresh();

private:
	std::map<std::string, std::string> displayNames;
	QComboBox *duration = nullptr;
	QCheckBox *gpu = nullptr;
	QPushButton *startStop = nullptr;
	QLabel *status = nullptr;
	QLabel *audioBackend = nullptr;
	QTreeWidget *table = nullptr;
	QTimer *timer = nullptr;
	bool active = false;
	bool shownValid = false;
	uint64_t shownFrames = 0;
	QString startError;

	void startOrStop();
	void showStatus(const SourceProfilerStatus &runStatus);
	void showResults(const SourceProfilerResults &results);
	void updateButton();

	static void runFinished(void *data, calldata *params);
};

} // namespace OBS
