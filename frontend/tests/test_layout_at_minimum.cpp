/* A tiling window manager can make the main window smaller than its minimum
 * size. The docks then keep their minimum sizes and lay on top of each other
 * and of the status bar (#7799). */
#include "../utility/LayoutAtMinimum.hpp"

#include <QApplication>
#include <QDockWidget>
#include <QEventLoop>
#include <QLabel>
#include <QLayout>
#include <QMenu>
#include <QMenuBar>
#include <QStatusBar>
#include <QTimer>

#include <cstdio>

namespace {

int failures = 0;

void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

/* Lets the main window lay out its docks. */
void settle()
{
	QEventLoop loop;
	QTimer::singleShot(50, &loop, &QEventLoop::quit);
	loop.exec();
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

struct Window {
	QMainWindow main;
	QSize minimum;
	QList<QWidget *> parts;

	Window()
	{
		auto *preview = new QWidget;
		preview->setMinimumSize(200, 100);
		main.setCentralWidget(preview);
		parts.append(preview);
		QDockWidget *last = nullptr;
		for (const char *name : {"Sources", "Mixer", "Controls"}) {
			auto *dock = new QDockWidget(name, &main);
			auto *contents = new QLabel("A text that needs more lines in a narrow dock", dock);
			contents->setWordWrap(true);
			contents->setMinimumSize(160, 150);
			dock->setWidget(contents);
			main.addDockWidget(Qt::BottomDockWidgetArea, dock);
			if (last) {
				main.splitDockWidget(last, dock, Qt::Horizontal);
			}
			last = dock;
			parts.append(dock);
		}
		for (const char *menu : {"File", "Edit", "Docks"}) {
			main.menuBar()->addMenu(menu)->addAction(menu);
		}
		parts.append(main.menuBar());
		parts.append(main.statusBar());
		LayoutAtMinimum(&main);
		/* Qt's own resize() stops at the minimum size: take it off the
		 * window. The layout still has its minimum. */
		minimum = main.minimumSizeHint();
		main.layout()->setSizeConstraint(QLayout::SetNoConstraint);
		main.setMinimumSize(1, 1);
		main.resize(900, 600);
		main.show();
		settle();
	}

	/* As a window manager does it, which does not ask for the minimum. */
	void force(const QSize &size)
	{
		main.resize(size);
		settle();
		check(main.size() == size, "the window has the forced size");
		LayoutCounter counter;
		main.installEventFilter(&counter);
		settle();
		check(counter.count == 0, "the layout has come to rest");
	}

	QList<QRect> places() const
	{
		QList<QRect> result;
		for (const QWidget *part : parts) {
			result.append(part->geometry());
		}
		return result;
	}

	bool overlap() const
	{
		for (qsizetype i = 0; i < parts.size(); i++) {
			for (qsizetype j = 0; j < i; j++) {
				if (parts[i]->geometry().intersects(parts[j]->geometry())) {
					return true;
				}
			}
		}
		return false;
	}
};

void test_too_small()
{
	Window w;
	const QList<QRect> before = w.places();
	check(!w.overlap(), "nothing overlaps in a large window");

	for (const QSize &size : {QSize(400, 200), QSize(900, 150), QSize(300, 600), QSize(100, 60)}) {
		w.force(size);
		check(!w.overlap(), "nothing overlaps in a window below its minimum size");
		const QSize layout = LayoutSize(&w.main);
		check(layout == size.expandedTo(w.minimum), "the contents get at least the minimum size");
		check(w.parts.last()->geometry().bottom() == layout.height() - 1, "the status bar is at the bottom");

		w.force(QSize(900, 600));
		check(w.places() == before, "everything is back in a large window");
	}
}

/* From one size below the minimum to the next, down to no room at all. */
void test_smaller_and_smaller()
{
	Window w;
	for (const QSize &size : {QSize(500, 300), QSize(400, 200), QSize(200, 72), QSize(100, 20), QSize(300, 150)}) {
		w.force(size);
		check(!w.overlap(), "nothing overlaps on the way");
	}
}

/* A dock that is shown while the window is too small. */
void test_layout_change()
{
	Window w;
	w.parts[1]->hide();
	settle();
	w.force(QSize(300, 200));
	w.parts[1]->show();
	settle();
	check(!w.overlap(), "nothing overlaps after a dock was shown");
}

void test_large_enough()
{
	Window w;
	check(LayoutSize(&w.main) == w.main.size(), "a large window lays out at its own size");
	w.force(w.minimum);
	check(!w.overlap(), "nothing overlaps at the minimum size");
	check(LayoutSize(&w.main) == w.main.size(), "so does a window at its minimum size");
}

} // namespace

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	test_too_small();
	test_smaller_and_smaller();
	test_layout_change();
	test_large_enough();

	std::printf("layout at minimum: %d failures\n", failures);
	return failures ? 1 : 0;
}
