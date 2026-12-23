/* Qt offscreen test of the real OBSGpuStatusDialog (#7456): its refresh runs
 * once a second, so it must not reset what the user works with. The offload
 * dropdowns keep their items, also while one is open, and the log excerpt
 * keeps its selection. */

#include "frontend/dialogs/OBSGpuStatusDialog.cpp.hpp"

#include <QAbstractItemView>
#include <QKeyEvent>
#include <QScrollBar>

#include <cstdio>

static int failures;

static void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

static void checkCount(int got, int want, const char *what)
{
	if (got != want) {
		std::fprintf(stderr, "FAIL: %s: got %d, want %d\n", what, got, want);
		failures++;
	}
}

/* The saved offload config that the dialog reads and writes. */
static GpuStatusViewModel::OffloadConfig savedConfig;
static int saves;

namespace GpuStatus {
bool Available()
{
	return true;
}
Info Query()
{
	return {};
}
GpuStatusViewModel::Strings LocalizedStrings()
{
	return {};
}
GpuStatusViewModel::OffloadConfig LoadOffloadConfig()
{
	return savedConfig;
}
void SaveOffloadConfig(const GpuStatusViewModel::OffloadConfig &config)
{
	savedConfig = config;
	saves++;
}
} // namespace GpuStatus

static GpuStatusViewModel::AdapterSnapshot gpu(int index, const char *name, int utilization)
{
	GpuStatusViewModel::AdapterSnapshot g;
	g.index = index;
	g.id = "gpu" + std::to_string(index);
	g.name = name;
	g.role = index == 0 ? "integrated" : "discrete";
	g.roles.composite = index == 0;
	g.utilization = utilization;
	return g;
}

/* One GPU that renders and `secondary` others. */
static GpuStatus::Info info(int secondary, int utilization, int logLines = 0)
{
	static const char *const names[] = {"Render", "Second", "Third", "Fourth"};
	GpuStatus::Info i;
	i.summary = "summary";
	i.model.capabilities.multiGpuEnumeration = true;
	i.model.capabilities.wholeGpuUtilization = true;
	i.model.capabilities.crossAdapterTransfer = true;
	for (int n = 0; n <= secondary; n++) {
		i.model.gpus.push_back(gpu(n, names[n], utilization));
	}
	for (int n = 0; n < logLines; n++) {
		i.logLines << QString("log line %1").arg(n);
		i.model.logLines.push_back("log line " + std::to_string(n));
	}
	return i;
}

/* Counts the rows that a dropdown loses or gets. */
struct RowCounter {
	int count = 0;
	explicit RowCounter(QComboBox *combo)
	{
		auto add = [this]() {
			count++;
		};
		QObject::connect(combo->model(), &QAbstractItemModel::rowsRemoved, combo, add);
		QObject::connect(combo->model(), &QAbstractItemModel::rowsInserted, combo, add);
		QObject::connect(combo->model(), &QAbstractItemModel::modelReset, combo, add);
	}
	int Take()
	{
		const int n = count;
		count = 0;
		return n;
	}
};

static void settle()
{
	for (int i = 0; i < 5; i++) {
		QApplication::sendPostedEvents();
		QApplication::processEvents();
	}
}

struct Host {
	GpuStatus::Info now;
	OBSGpuStatusDialog dialog;
	QComboBox *target = nullptr;
	QComboBox *policy = nullptr;
	QPlainTextEdit *log = nullptr;

	explicit Host(const GpuStatus::Info &first) : now(first), dialog(nullptr, [this]() { return now; })
	{
		/* The host owns it, not the heap. */
		dialog.setAttribute(Qt::WA_DeleteOnClose, false);
		dialog.show();
		settle();
		const auto combos = dialog.findChildren<QComboBox *>();
		checkCount(static_cast<int>(combos.size()), 2, "offload dropdowns in the dialog");
		target = combos.value(0);
		policy = combos.value(1);
		log = dialog.findChild<QPlainTextEdit *>();
		saves = 0;
	}
	void Refresh(const GpuStatus::Info &next)
	{
		now = next;
		dialog.RefreshNow();
		settle();
	}
};

static void test_steady_refresh_keeps_the_items()
{
	savedConfig = {true, "gpu2", "copy_engine_raw"};
	Host host(info(2, 10));
	checkCount(host.target->count(), 3, "auto and two GPUs");
	checkCount(host.target->currentIndex(), 2, "the saved GPU is selected");
	checkCount(host.policy->currentIndex(), 1, "the saved policy is selected");
	RowCounter target(host.target);
	RowCounter policy(host.policy);
	for (int i = 0; i < 20; i++) {
		host.Refresh(info(2, i));
	}
	checkCount(target.Take(), 0, "GPU dropdown changes in 20 equal refreshes");
	checkCount(policy.Take(), 0, "policy dropdown changes in 20 equal refreshes");
	checkCount(saves, 0, "config writes without a choice by the user");
}

static void test_open_dropdown_keeps_the_highlight()
{
	savedConfig = {true, "", "auto"};
	Host host(info(2, 10));
	host.target->showPopup();
	settle();
	check(host.target->view()->isVisible(), "the dropdown is open");
	host.target->view()->setCurrentIndex(host.target->model()->index(2, 0));
	host.Refresh(info(2, 50));
	check(host.target->view()->isVisible(), "a refresh leaves the dropdown open");
	checkCount(host.target->view()->currentIndex().row(), 2, "highlighted row after a refresh");

	/* A GPU disappears while the list is open. */
	RowCounter rows(host.target);
	host.Refresh(info(1, 50));
	checkCount(rows.Take(), 0, "changes to an open list");
	checkCount(host.target->view()->currentIndex().row(), 2, "highlighted row after a GPU disappears");
	host.target->hidePopup();
	settle();
	host.Refresh(info(1, 50));
	checkCount(host.target->count(), 2, "items after the dropdown closes");
	checkCount(saves, 0, "config writes without a choice by the user");
}

static void test_choice_in_an_open_dropdown_is_saved()
{
	savedConfig = {true, "", "auto"};
	Host host(info(2, 10));
	host.target->showPopup();
	settle();
	host.target->view()->setCurrentIndex(host.target->model()->index(2, 0));
	host.Refresh(info(2, 50));
	QKeyEvent enter(QEvent::KeyPress, Qt::Key_Return, Qt::NoModifier);
	QApplication::sendEvent(host.target->view(), &enter);
	settle();
	check(!host.target->view()->isVisible(), "Enter closes the dropdown");
	check(savedConfig.targetAdapterId == "gpu2", "the highlighted GPU is saved");
	host.Refresh(info(2, 50));
	checkCount(host.target->currentIndex(), 2, "selected GPU after the next refresh");
}

/* The highlighted GPU disappears while the list is open, and the user still
 * chooses it. `saved` is the config's GPU before that, `want` after it. */
static void choose_a_removed_gpu(const char *saved, const char *want, int wantIndex)
{
	savedConfig = {true, saved, "copy_engine_raw"};
	Host host(info(2, 10));
	host.target->showPopup();
	settle();
	host.target->view()->setCurrentIndex(host.target->model()->index(2, 0));
	host.Refresh(info(1, 50));
	QKeyEvent enter(QEvent::KeyPress, Qt::Key_Return, Qt::NoModifier);
	QApplication::sendEvent(host.target->view(), &enter);
	settle();
	check(!host.target->view()->isVisible(), "Enter closes the dropdown");
	if (savedConfig.targetAdapterId != want) {
		std::fprintf(stderr, "FAIL: saved GPU after choosing a removed one: got '%s', want '%s'\n",
			     savedConfig.targetAdapterId.c_str(), want);
		failures++;
	}
	check(savedConfig.policy == "copy_engine_raw", "the policy stays");
	host.Refresh(info(1, 50));
	checkCount(host.target->count(), 2, "items after the GPU disappeared");
	checkCount(host.target->currentIndex(), wantIndex, "the shown GPU is the saved one");
	check(host.target->currentData().toString().toStdString() == savedConfig.targetAdapterId,
	      "the shown and the saved GPU agree");
}

static void test_a_removed_gpu_is_not_saved()
{
	choose_a_removed_gpu("", "", 0);
	choose_a_removed_gpu("gpu1", "gpu1", 1);
}

static void test_new_gpus_and_config_are_shown()
{
	savedConfig = {true, "", "auto"};
	Host host(info(1, 10));
	host.Refresh(info(3, 10));
	checkCount(host.target->count(), 4, "items after two GPUs appear");
	check(host.target->itemText(3).startsWith("Fourth"), "the new GPU's name");
	auto renamed = info(3, 10);
	renamed.model.gpus[1].name = "Renamed";
	host.Refresh(renamed);
	check(host.target->itemText(1).startsWith("Renamed"), "a changed name is shown");

	/* Changed outside the dialog. */
	savedConfig = {true, "GPU3", "pre_convert_yuv"};
	host.Refresh(renamed);
	checkCount(host.target->currentIndex(), 3, "GPU from the changed config");
	checkCount(host.policy->currentIndex(), 2, "policy from the changed config");
	savedConfig.targetAdapterId = "gone";
	savedConfig.policy = "unknown";
	host.Refresh(renamed);
	checkCount(host.target->currentIndex(), 0, "an unknown GPU shows auto");
	checkCount(host.policy->currentIndex(), 0, "an unknown policy shows auto");
	checkCount(saves, 0, "config writes without a choice by the user");
}

static void test_log_keeps_selection_and_scroll()
{
	savedConfig = {};
	Host host(info(1, 10, 60));
	check(host.log && host.log->isVisibleTo(&host.dialog), "the log excerpt is shown");
	host.log->selectAll();
	host.log->verticalScrollBar()->setValue(20);
	const int scroll = host.log->verticalScrollBar()->value();
	check(scroll > 0, "the log excerpt scrolls");
	host.Refresh(info(1, 20, 60));
	check(host.log->textCursor().hasSelection(), "a refresh keeps the selected log text");
	checkCount(host.log->verticalScrollBar()->value(), scroll, "log scroll position after a refresh");
	host.Refresh(info(1, 20, 61));
	check(host.log->toPlainText().endsWith("log line 60"), "a new log line is shown");
}

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);
	test_steady_refresh_keeps_the_items();
	test_open_dropdown_keeps_the_highlight();
	test_choice_in_an_open_dropdown_is_saved();
	test_a_removed_gpu_is_not_saved();
	test_new_gpus_and_config_are_shown();
	test_log_keeps_selection_and_scroll();
	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("OK");
	return 0;
}
