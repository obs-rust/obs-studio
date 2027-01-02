/* Qt offscreen test of the real OBSGpuStatusDialog (#7456): its refresh runs
 * once a second, so it must not reset what the user works with. The offload
 * dropdowns keep their items, also while one is open, and the log excerpt
 * keeps its selection. The cards keep their widgets and set only new values. */

#include "frontend/dialogs/OBSGpuStatusDialog.cpp.hpp"

#include <QAbstractItemView>
#include <QKeyEvent>
#include <QPointer>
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

/* Every part of the four cards, with values that depend on `value`. */
static GpuStatus::Info cards(int value)
{
	auto i = info(1, value);
	const auto bytes = static_cast<uint64_t>(value + 1) << 30;
	auto &caps = i.model.capabilities;
	caps.topExternalProcesses = true;
	caps.vramUsage = true;
	caps.scope = "same_user";
	caps.engines.render3d = true;
	caps.engines.videoEncode = true;
	auto &active = i.model.gpus[0];
	active.engines.render3d = value;
	active.engines.videoEncode = value / 2;
	for (auto &g : i.model.gpus) {
		g.vram = GpuStatusViewModel::VramMetrics{bytes, uint64_t{100} << 30, std::nullopt, std::nullopt};
	}
	active.topProcesses = {{1, "obs", value, bytes, true}, {2, "game", value / 2, bytes / 2, false}};
	GpuStatusViewModel::CrossAdapterTransferSummary transfer;
	transfer.sourceAdapter = "Render";
	transfer.destAdapter = "Second";
	transfer.copyLatencyNs = static_cast<uint64_t>(value) * 1000000;
	transfer.throughputMbS = value * 10.0;
	transfer.transport = "Shared";
	i.model.crossAdapterTransfer = transfer;
	return i;
}

/* What a layout shows, and how: one line per widget. */
static void describe(const QLayout *layout, int depth, QStringList &out)
{
	const QMargins m = layout->contentsMargins();
	out << QString("%1layout %2 %3,%4,%5,%6 items %7")
			.arg(QString(depth, ' '))
			.arg(layout->spacing())
			.arg(m.left())
			.arg(m.top())
			.arg(m.right())
			.arg(m.bottom())
			.arg(layout->count());
	for (int n = 0; n < layout->count(); n++) {
		QLayoutItem *item = layout->itemAt(n);
		if (item->layout()) {
			describe(item->layout(), depth + 1, out);
		}
		QWidget *w = item->widget();
		if (!w) {
			continue;
		}
		QString line = QString("%1%2 hidden %3 bold %4 size %5 min %6 style %7")
				       .arg(QString(depth + 1, ' '), w->metaObject()->className())
				       .arg(w->isHidden())
				       .arg(w->font().bold())
				       .arg(w->font().pointSizeF())
				       .arg(w->minimumWidth())
				       .arg(w->styleSheet());
		if (const auto *label = qobject_cast<QLabel *>(w)) {
			line += QString(" text '%1' align %2 wrap %3")
					.arg(label->text())
					.arg(static_cast<int>(label->alignment()))
					.arg(label->wordWrap());
		} else if (const auto *bar = qobject_cast<QProgressBar *>(w)) {
			line += QString(" value %1").arg(bar->value());
		}
		out << line;
		/* A hidden card can keep old rows. */
		if (w->layout() && !w->isHidden()) {
			describe(w->layout(), depth + 1, out);
		}
	}
}

static QStringList describe(const OBSGpuStatusDialog &dialog)
{
	QStringList out;
	const QWidget *content = dialog.findChild<QScrollArea *>()->widget();
	describe(content->layout(), 0, out);
	return out;
}

/* After a refresh the dialog must show what a new one shows. */
static void checkLikeNew(const Host &host, const char *what)
{
	Host fresh(host.now);
	if (host.dialog.IsCompactMode()) {
		fresh.dialog.SetCompactMode(true);
		settle();
	}
	const QStringList got = describe(host.dialog);
	const QStringList want = describe(fresh.dialog);
	for (int n = 0; n < std::max(got.size(), want.size()); n++) {
		if (got.value(n) != want.value(n)) {
			std::fprintf(stderr, "FAIL: %s: line %d\n  got  %s\n  want %s\n", what, n,
				     qPrintable(got.value(n)), qPrintable(want.value(n)));
			failures++;
			return;
		}
	}
}

/* The widgets of the dialog now, to see later which are still in it. */
struct WidgetSnapshot {
	const QWidget *root;
	QList<QPointer<QWidget>> widgets;
	explicit WidgetSnapshot(const QWidget &dialog) : root(&dialog)
	{
		for (QWidget *w : dialog.findChildren<QWidget *>()) {
			widgets << w;
		}
	}
	/* Not isAncestorOf(): it leaves out the lists of the dropdowns, which are
	 * windows. */
	bool InDialog(const QWidget *w) const
	{
		while (w && w != root) {
			w = w->parentWidget();
		}
		return w == root;
	}
	int Gone() const
	{
		int n = 0;
		for (const auto &w : widgets) {
			n += !w || !InDialog(w);
		}
		return n;
	}
};

static bool shows(const Host &host, const QString &text)
{
	return describe(host.dialog).join('\n').contains("text '" + text + "'");
}

static void test_steady_refresh_keeps_the_card_widgets()
{
	savedConfig = {};
	Host host(cards(10));
	check(host.dialog.IsSystemGpusCardVisible() && host.dialog.IsSplitGpuCardVisible() &&
		      host.dialog.IsEnginesCardVisible() && host.dialog.IsTopConsumersCardVisible(),
	      "all four cards are shown");
	const WidgetSnapshot before(host.dialog);
	for (int value = 11; value <= 30; value++) {
		host.Refresh(cards(value));
	}
	checkCount(before.Gone(), 0, "widgets replaced in 20 refreshes with new values");
	checkCount(static_cast<int>(host.dialog.findChildren<QWidget *>().size()),
		   static_cast<int>(before.widgets.size()), "widgets after 20 refreshes");
	check(shows(host, "30%"), "the new utilization");
	check(shows(host, "VRAM: 31.0 GB / 100.0 GB"), "the new VRAM use");
	check(shows(host, "30.00 ms"), "the new copy latency");
	checkLikeNew(host, "new values");
}

/* Each change of what a card has shows like in a new dialog, and so does
 * the way back. */
static void test_changed_cards_look_like_new()
{
	using Change = void (*)(GpuStatusViewModel::ReportModel &);
	static const struct {
		const char *what;
		Change change;
	} changes[] = {
		{"a GPU appears", [](auto &m) { m.gpus.push_back(gpu(2, "Third", 5)); }},
		{"a GPU disappears", [](auto &m) { m.gpus.pop_back(); }},
		{"no GPUs", [](auto &m) { m.gpus.clear(); }},
		{"the GPUs swap", [](auto &m) { std::swap(m.gpus[0], m.gpus[1]); }},
		{"another role", [](auto &m) { m.gpus[1].role = "virtual"; }},
		{"the encoder moves", [](auto &m) { m.gpus[1].roles.encode = true; }},
		{"no utilization", [](auto &m) { m.gpus[0].utilization.reset(); }},
		{"no VRAM values", [](auto &m) { m.gpus[0].vram.reset(); }},
		{"no transfer", [](auto &m) { m.crossAdapterTransfer.reset(); }},
		{"another transport", [](auto &m) { m.crossAdapterTransfer->transport.clear(); }},
		{"dropped frames", [](auto &m) { m.crossAdapterTransfer->droppedFrames = 7; }},
		{"an engine appears",
		 [](auto &m) {
			 m.capabilities.engines.compute = true;
			 m.gpus[0].engines.compute = 3;
		 }},
		{"an engine disappears", [](auto &m) { m.gpus[0].engines.render3d.reset(); }},
		{"a process appears",
		 [](auto &m) {
			 m.gpus[0].topProcesses.insert(m.gpus[0].topProcesses.begin(), {3, "new", 9, 5, false});
		 }},
		{"the processes swap",
		 [](auto &m) { std::swap(m.gpus[0].topProcesses[0], m.gpus[0].topProcesses[1]); }},
		{"a process without values",
		 [](auto &m) {
			 m.gpus[0].topProcesses[1].percent.reset();
			 m.gpus[0].topProcesses[1].vramBytes.reset();
		 }},
		{"no processes", [](auto &m) { m.gpus[0].topProcesses.clear(); }},
		{"another scope", [](auto &m) { m.capabilities.scope = "excludes_media_engine"; }},
		{"no scope notice", [](auto &m) { m.capabilities.scope = "full_system"; }},
	};
	savedConfig = {};
	Host host(cards(10));
	for (const auto &c : changes) {
		auto next = cards(20);
		c.change(next.model);
		host.Refresh(next);
		checkLikeNew(host, c.what);
		host.Refresh(cards(10));
		checkLikeNew(host, c.what);
	}
	host.dialog.SetCompactMode(true);
	settle();
	checkLikeNew(host, "compact");
	host.dialog.SetCompactMode(false);
	settle();
	checkLikeNew(host, "not compact");
}

/* A GPU that appears must not cost the rows that stay. */
static void test_a_new_row_keeps_the_others()
{
	savedConfig = {};
	Host host(cards(10));
	const WidgetSnapshot before(host.dialog);
	auto next = cards(10);
	next.model.gpus.push_back(gpu(2, "Third", 5));
	next.model.gpus[0].topProcesses.push_back({3, "new", 9, 5, false});
	host.Refresh(next);
	checkCount(before.Gone(), 0, "widgets replaced when a GPU and a process appear");
}

/* The report's notice is shown as it is, and hidden when there is none (#8331). */
static void test_notice_follows_the_report()
{
	GpuStatus::Info i = info(0, 10);
	Host host(i);
	auto *notice = host.dialog.findChild<QFrame *>("rendererNoticeBanner");
	check(notice != nullptr, "the dialog has a notice banner");
	if (!notice) {
		return;
	}
	check(notice->isHidden(), "no banner without a notice");
	i.notice = "It can crash <now>";
	host.Refresh(i);
	check(notice->isVisible(), "the banner shows a notice");
	auto *label = notice->findChild<QLabel *>();
	check(label && label->text() == i.notice && label->textFormat() == Qt::PlainText, "the notice's own text");
	i.notice.clear();
	host.Refresh(i);
	check(notice->isHidden(), "the banner goes with the notice");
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
	test_steady_refresh_keeps_the_card_widgets();
	test_changed_cards_look_like_new();
	test_a_new_row_keeps_the_others();
	test_notice_follows_the_report();
	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("OK");
	return 0;
}
