/* Dock sizes after the main window is narrowed and widened again
 * (obs-rust/obs-studio#2225). OBS's default layout puts the Scenes, Sources,
 * Audio Mixer, Transitions and Controls docks in one row along the bottom.
 * Narrowing the window below the docks' minimum widths shrank each of them to
 * its minimum, and widening it again shared the width out equally, so a
 * layout the user had sized by hand came back with every dock the same width.
 *
 * Builds a QMainWindow with such a row of docks, plus the adapter OBSBasic
 * installs (frontend/utility/DockLayout, with the frontend's Rust model,
 * obs-rust/obs-studio#5230), on Qt's offscreen platform. The user sizes docks
 * with a real separator drag: only that changes the sizes the model keeps. */

#include <QApplication>
#include <QDockWidget>
#include <QEvent>
#include <QLabel>
#include <QLayout>
#include <QMainWindow>
#include <QTest>

#include "frontend/utility/DockLayout.hpp"
#include "frontend/utility/LayoutAtMinimum.hpp"

#include <string>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdlib.h>
extern "C" {
#include <cmocka.h>
}

/* Waits until every dock of every window keeps its geometry over three
 * event-loop passes in a row, for at most 3 s. A resize lays the docks out
 * in later events, and DockLayout puts the sizes back in a queued call
 * after that; a fixed wait ends too early in a slow build (an ASan build
 * with full malloc stacks runs this test 4 times slower, #3366). */
static void settle()
{
	QList<QRect> last;
	int stable = 0;
	for (int i = 0; i < 150 && stable < 3; i++) {
		QTest::qWait(20);
		QList<QRect> now;
		for (QWidget *top : QApplication::topLevelWidgets()) {
			now.append(top->geometry());
			for (QDockWidget *dock : top->findChildren<QDockWidget *>()) {
				now.append(dock->geometry());
			}
		}
		stable = now == last ? stable + 1 : 0;
		last = now;
	}
}

static const int dock_min_width = 150;
static const QList<int> hand_sized = {720, 224, 256, 200, 200};

struct Fixture {
	QMainWindow *window = nullptr;
	DockLayout *layout = nullptr;
	QList<QDockWidget *> docks;
};

static int setup(void **state)
{
	auto *f = new Fixture;
	f->window = new QMainWindow;
	f->window->setCentralWidget(new QLabel(QStringLiteral("preview")));
	f->layout = new DockLayout(f->window);
	for (int i = 0; i < hand_sized.size(); i++) {
		auto *dock = new QDockWidget(QString::number(i));
		dock->setObjectName(QStringLiteral("dock%1").arg(i));
		dock->setWidget(new QLabel(QStringLiteral("contents")));
		dock->widget()->setMinimumWidth(dock_min_width);
		f->window->addDockWidget(Qt::BottomDockWidgetArea, dock);
		if (i) {
			f->window->splitDockWidget(f->docks.last(), dock, Qt::Horizontal);
		}
		f->docks.append(dock);
	}
	f->window->resize(1600, 900);
	f->window->show();
	settle();
	f->window->resizeDocks(f->docks, hand_sized, Qt::Horizontal);
	settle();
	/* The layout OBSBasic sets up, as at a first start or Reset Docks. */
	f->layout->Start(nullptr, f->window->saveState());
	settle();
	*state = f;
	return 0;
}

/* The user drags the separator that starts at `x` (between two docks of the
 * bottom row, or the edge of the side column) by `dx`, in several moves with
 * the events of each processed: Qt resizes the docks while it moves. */
static void drag_separator(QMainWindow *window, QPoint at, int dx)
{
	QTest::mousePress(window->windowHandle(), Qt::LeftButton, Qt::NoModifier, at);
	for (int step = 1; step <= 5; step++) {
		QTest::mouseMove(window->windowHandle(), at + QPoint(dx * step / 5, 0));
		QTest::qWait(20);
	}
	QTest::mouseRelease(window->windowHandle(), Qt::LeftButton, Qt::NoModifier, at + QPoint(dx, 0));
	settle();
}

static int teardown(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	delete f->window;
	delete f;
	return 0;
}

static QList<int> widths(const Fixture *f)
{
	QList<int> result;
	for (QDockWidget *dock : f->docks) {
		result.append(dock->width());
	}
	return result;
}

static void print_widths(const char *when, const QList<int> &w)
{
	printf("%s:", when);
	for (int width : w) {
		printf(" %d", width);
	}
	printf("\n");
}

/* Each dock's share of the row is within 2 percentage points of before. */
static void assert_same_shares(const QList<int> &before, const QList<int> &after)
{
	int total_before = 0, total_after = 0;
	for (int i = 0; i < before.size(); i++) {
		total_before += before[i];
		total_after += after[i];
	}
	for (int i = 0; i < before.size(); i++) {
		int share_before = before[i] * 1000 / total_before;
		int share_after = after[i] * 1000 / total_after;
		if (abs(share_before - share_after) > 20) {
			print_error("dock %d: %d.%d%% of the row before, %d.%d%% after\n", i, share_before / 10,
				    share_before % 10, share_after / 10, share_after % 10);
			fail();
		}
	}
}

static void narrow_then_wide_keeps_shares(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	const QList<int> before = widths(f);
	print_widths("before", before);

	f->window->resize(700, 900);
	settle();
	print_widths("narrow", widths(f));
	/* The narrow window really clamps the docks to their minimum. */
	for (int width : widths(f)) {
		assert_true(width <= dock_min_width + 10);
	}

	f->window->resize(1600, 900);
	settle();
	const QList<int> after = widths(f);
	print_widths("after", after);
	assert_same_shares(before, after);
}

static void narrow_in_steps_then_wide_keeps_shares(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	const QList<int> before = widths(f);

	/* Dragging the window edge: many small resizes. */
	for (int w = 1600; w >= 700; w -= 50) {
		f->window->resize(w, 900);
		QTest::qWait(10);
	}
	for (int w = 700; w <= 1600; w += 50) {
		f->window->resize(w, 900);
		QTest::qWait(10);
	}
	settle();
	const QList<int> after = widths(f);
	print_widths("after steps", after);
	assert_same_shares(before, after);
}

static void dragged_separator_is_kept(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	/* The user re-sizes the docks by hand after the first layout. */
	QDockWidget *first = f->docks.first();
	drag_separator(f->window, QPoint(first->x() + first->width() + 2, first->y() + first->height() / 2), -300);
	const QList<int> before = widths(f);
	print_widths("dragged", before);
	assert_true(before[0] < hand_sized[0] - 200);

	f->window->resize(700, 900);
	settle();
	f->window->resize(1600, 900);
	settle();
	assert_same_shares(before, widths(f));
}

/* Counts how often the window lays itself out again. */
class LayoutCounter : public QObject {
public:
	int count = 0;

	bool eventFilter(QObject *, QEvent *event) override
	{
		count += event->type() == QEvent::LayoutRequest;
		return false;
	}
};

/* A window manager makes the window smaller than its minimum size (#7799). */
static void below_the_minimum_size_keeps_shares(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	LayoutAtMinimum(f->window);
	const QList<int> before = widths(f);

	f->window->layout()->setSizeConstraint(QLayout::SetNoConstraint);
	f->window->setMinimumSize(1, 1);
	f->window->resize(300, 120);
	settle();
	print_widths("below the minimum", widths(f));
	assert_int_equal(f->window->width(), 300);
	for (int width : widths(f)) {
		assert_true(width >= dock_min_width);
	}

	LayoutCounter counter;
	f->window->installEventFilter(&counter);
	QTest::qWait(200);
	printf("%d layouts at rest\n", counter.count);
	assert_int_equal(counter.count, 0);

	f->window->resize(1600, 900);
	settle();
	print_widths("large again", widths(f));
	assert_same_shares(before, widths(f));
}

static void unclamped_resize_is_untouched(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	const QList<int> before = widths(f);

	/* Wide enough that no dock reaches its minimum: Qt keeps the shares. */
	f->window->resize(1400, 900);
	settle();
	f->window->resize(1600, 900);
	settle();
	assert_same_shares(before, widths(f));
}

/* The first two docks of the row share a tab group. After a separator drag, a
 * click on the other tab brought back that tab's width from before the drag,
 * and resized every dock beside it (obs-rust/obs-studio#7665). */
static void a_tab_click_keeps_the_dragged_width(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	QDockWidget *tabs[] = {f->docks[0], f->docks[1]};
	f->window->tabifyDockWidget(tabs[0], tabs[1]);
	settle();
	for (QDockWidget *tab : tabs) {
		tab->raise();
		settle();
	}

	QDockWidget *shown = tabs[1];
	const int before = shown->width();
	drag_separator(f->window, QPoint(shown->x() + shown->width() + 2, shown->y() + shown->height() / 2), -300);
	const int dragged = shown->width();
	const int neighbour = f->docks[2]->width();
	assert_true(dragged < before - 200);

	for (int click = 0; click < 4; click++) {
		QDockWidget *tab = tabs[click % 2];
		tab->raise();
		settle();
		printf("tab %d: %d px, its neighbour %d px\n", click % 2, tab->width(), f->docks[2]->width());
		assert_true(abs(tab->width() - dragged) <= 2);
		assert_true(abs(f->docks[2]->width() - neighbour) <= 2);
	}
}

/* OBS's default layout also has a column on the left: Scenes above Sources,
 * the full height of the window, beside the preview and the bottom row.
 * Narrowing the window shrank the column, and widening it again gave all of
 * the new width to the preview, so the column stayed narrow. */
struct ColumnFixture {
	QMainWindow *window = nullptr;
	QList<QDockWidget *> column;
	DockLayout *layout = nullptr;
};

static const int column_width = 280;

static int setup_column(void **state)
{
	auto *f = new ColumnFixture;
	f->window = new QMainWindow;
	f->window->setCentralWidget(new QLabel(QStringLiteral("preview")));
	/* As OBSBasic does with its side docks set to full height. */
	f->window->setCorner(Qt::TopLeftCorner, Qt::LeftDockWidgetArea);
	f->window->setCorner(Qt::BottomLeftCorner, Qt::LeftDockWidgetArea);
	f->layout = new DockLayout(f->window);
	for (int i = 0; i < 2; i++) {
		auto *dock = new QDockWidget(QString::number(i));
		dock->setObjectName(QStringLiteral("side%1").arg(i));
		dock->setWidget(new QLabel(QStringLiteral("contents")));
		dock->widget()->setMinimumWidth(dock_min_width);
		f->window->addDockWidget(Qt::LeftDockWidgetArea, dock, Qt::Vertical);
		f->column.append(dock);
	}
	/* The bottom row beside it: its minimum widths are what force the
	 * column to shrink when the window narrows. */
	QDockWidget *previous = nullptr;
	for (int i = 0; i < 3; i++) {
		auto *dock = new QDockWidget(QString::number(i));
		dock->setObjectName(QStringLiteral("bottom%1").arg(i));
		dock->setWidget(new QLabel(QStringLiteral("contents")));
		dock->widget()->setMinimumWidth(dock_min_width);
		f->window->addDockWidget(Qt::BottomDockWidgetArea, dock);
		if (previous) {
			f->window->splitDockWidget(previous, dock, Qt::Horizontal);
		}
		previous = dock;
	}
	f->window->resize(1600, 900);
	f->window->show();
	settle();
	f->window->resizeDocks({f->column.first()}, {column_width}, Qt::Horizontal);
	settle();
	f->layout->Start(nullptr, f->window->saveState());
	settle();
	*state = f;
	return 0;
}

static int teardown_column(void **state)
{
	auto *f = static_cast<ColumnFixture *>(*state);
	delete f->window;
	delete f;
	return 0;
}

static void assert_column_width(const ColumnFixture *f, int expected)
{
	for (QDockWidget *dock : f->column) {
		if (abs(dock->width() - expected) > 4) {
			print_error("%s is %d px wide, expected %d\n", qPrintable(dock->objectName()), dock->width(),
				    expected);
			fail();
		}
	}
}

static void side_column_comes_back_after_narrow_then_wide(void **state)
{
	auto *f = static_cast<ColumnFixture *>(*state);
	assert_column_width(f, column_width);

	f->window->resize(700, 900);
	settle();
	printf("narrow: window %d px, column %d px\n", f->window->width(), f->column.first()->width());
	/* The narrow window really shrinks the column. */
	assert_true(f->column.first()->width() < column_width - 30);

	f->window->resize(1600, 900);
	settle();
	printf("after: column %d px\n", f->column.first()->width());
	assert_column_width(f, column_width);
}

static void side_column_comes_back_after_steps(void **state)
{
	auto *f = static_cast<ColumnFixture *>(*state);

	/* Dragging the window edge: many small resizes. */
	for (int w = 1600; w >= 700; w -= 50) {
		f->window->resize(w, 900);
		QTest::qWait(10);
	}
	for (int w = 700; w <= 1600; w += 50) {
		f->window->resize(w, 900);
		QTest::qWait(10);
	}
	settle();
	printf("after steps: column %d px\n", f->column.first()->width());
	assert_column_width(f, column_width);
}

static void dragged_column_width_is_kept(void **state)
{
	auto *f = static_cast<ColumnFixture *>(*state);
	/* The user drags the column's edge after the first layout. */
	QDockWidget *top = f->column.first();
	drag_separator(f->window, QPoint(top->x() + top->width() + 2, top->y() + top->height() / 2), 120);
	const int dragged = f->column.first()->width();
	assert_true(dragged > column_width + 50);

	f->window->resize(700, 900);
	settle();
	f->window->resize(1600, 900);
	settle();
	assert_column_width(f, dragged);
}

/* The same column with its two docks in one tab group: the one in the
 * background is outside the window, and the column was not kept (#7665). */
static void a_column_of_tabs_comes_back_after_narrow_then_wide(void **state)
{
	auto *f = static_cast<ColumnFixture *>(*state);
	f->window->tabifyDockWidget(f->column[0], f->column[1]);
	settle();
	for (QDockWidget *tab : {f->column[1], f->column[0]}) {
		tab->raise();
		settle();
	}
	QDockWidget *shown = f->column[0];
	const int before = shown->width();

	f->window->resize(500, 900);
	settle();
	assert_true(shown->width() < before);
	f->window->resize(1600, 900);
	settle();
	assert_int_equal(shown->width(), before);
}

/* The state the app writes to its ini must not be a clamped one: a session
 * that is narrow when it saves would otherwise come back cramped at full
 * width on the next start (obs-rust/obs-studio#2225). */
static QList<int> restored_widths(const QByteArray &state, const std::string &sizes)
{
	QMainWindow window;
	window.setCentralWidget(new QLabel(QStringLiteral("preview")));
	DockLayout layout(&window);
	QList<QDockWidget *> docks;
	for (int i = 0; i < hand_sized.size(); i++) {
		auto *dock = new QDockWidget(QString::number(i));
		dock->setObjectName(QStringLiteral("dock%1").arg(i));
		dock->setWidget(new QLabel(QStringLiteral("contents")));
		dock->widget()->setMinimumWidth(dock_min_width);
		window.addDockWidget(Qt::BottomDockWidgetArea, dock);
		if (i) {
			window.splitDockWidget(docks.last(), dock, Qt::Horizontal);
		}
		docks.append(dock);
	}
	window.resize(1600, 900);
	window.show();
	assert_true(window.restoreState(state));
	layout.Start(sizes.c_str(), state);
	settle();

	QList<int> result;
	for (QDockWidget *dock : docks) {
		result.append(dock->width());
	}
	return result;
}

static void clamped_layout_is_not_the_saved_state(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	const QList<int> before = widths(f);
	print_widths("before", before);

	f->window->resize(700, 900);
	settle();
	print_widths("narrow", widths(f));
	for (int width : widths(f)) {
		assert_true(width <= dock_min_width + 10);
	}

	const QByteArray saved = f->layout->StateToSave();
	const QList<int> after = restored_widths(saved, f->layout->SizesRecord(saved));
	print_widths("saved while narrow, restored at 1600", after);
	assert_same_shares(before, after);
}

/* The other half of the same loss: the layout the ini already holds. A window
 * restored on a display too small for it comes up with every dock at its
 * minimum, and saving from that first session overwrote the layout the user
 * still had (obs-rust/obs-studio#2225). */
static void restored_layout_survives_a_narrow_first_session(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	const QList<int> before = widths(f);
	print_widths("hand sized", before);
	/* What the app wrote to its ini from a non-clamped session. */
	const QByteArray saved = f->layout->StateToSave();
	const std::string sizes = f->layout->SizesRecord(saved);

	/* The next start: that layout restored into a window narrower than the
	 * docks' minimum widths. */
	QMainWindow window;
	window.setCentralWidget(new QLabel(QStringLiteral("preview")));
	auto *layout = new DockLayout(&window);
	QList<QDockWidget *> docks;
	for (int i = 0; i < hand_sized.size(); i++) {
		auto *dock = new QDockWidget(QString::number(i));
		dock->setObjectName(QStringLiteral("dock%1").arg(i));
		dock->setWidget(new QLabel(QStringLiteral("contents")));
		dock->widget()->setMinimumWidth(dock_min_width);
		window.addDockWidget(Qt::BottomDockWidgetArea, dock);
		if (i) {
			window.splitDockWidget(docks.last(), dock, Qt::Horizontal);
		}
		docks.append(dock);
	}
	window.resize(700, 900);
	window.show();
	assert_true(window.restoreState(saved));
	layout->Start(sizes.c_str(), saved);
	settle();

	QList<int> narrow;
	for (QDockWidget *dock : docks) {
		narrow.append(dock->width());
	}
	print_widths("restored narrow", narrow);
	/* The narrow window really clamps the docks to their minimum. */
	for (int width : narrow) {
		assert_true(width <= dock_min_width + 10);
	}

	const QByteArray again = layout->StateToSave();
	const QList<int> after = restored_widths(again, layout->SizesRecord(again));
	print_widths("saved from the narrow start, restored at 1600", after);
	assert_same_shares(before, after);
}

int main(int argc, char **argv)
{
#ifndef OBS_FRONTEND_RUST
	(void)argc;
	(void)argv;
	fprintf(stderr, "test_dock_proportions needs the frontend's Rust (obs_frontend-static)\n");
	return 1;
#else
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(narrow_then_wide_keeps_shares, setup, teardown),
		cmocka_unit_test_setup_teardown(narrow_in_steps_then_wide_keeps_shares, setup, teardown),
		cmocka_unit_test_setup_teardown(dragged_separator_is_kept, setup, teardown),
		cmocka_unit_test_setup_teardown(below_the_minimum_size_keeps_shares, setup, teardown),
		cmocka_unit_test_setup_teardown(unclamped_resize_is_untouched, setup, teardown),
		cmocka_unit_test_setup_teardown(a_tab_click_keeps_the_dragged_width, setup, teardown),
		cmocka_unit_test_setup_teardown(side_column_comes_back_after_narrow_then_wide, setup_column,
						teardown_column),
		cmocka_unit_test_setup_teardown(side_column_comes_back_after_steps, setup_column, teardown_column),
		cmocka_unit_test_setup_teardown(dragged_column_width_is_kept, setup_column, teardown_column),
		cmocka_unit_test_setup_teardown(a_column_of_tabs_comes_back_after_narrow_then_wide, setup_column,
						teardown_column),
		cmocka_unit_test_setup_teardown(clamped_layout_is_not_the_saved_state, setup, teardown),
		cmocka_unit_test_setup_teardown(restored_layout_survives_a_narrow_first_session, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
#endif
}
