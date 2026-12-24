/* The controls of a dock scroll when the dock is low: they must not set the
 * least height of the window (#7665). */
#include "../utility/ShrinkableControls.hpp"

#include <QApplication>
#include <QDockWidget>
#include <QEventLoop>
#include <QMainWindow>
#include <QTimer>
#include <QVBoxLayout>

#include <cstdio>

namespace {

constexpr int kRow = 30;
constexpr int kRows = 8;
constexpr int kExtra = 400;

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

/* A dock like the Portrait / Landscape Canvas: a preview, then controls, with
 * a section that one of the modes shows. */
struct Window {
	QMainWindow main;
	QWidget *preview = new QWidget;
	QWidget *extra = new QWidget;
	QWidget *controls = new QWidget;
	ShrinkableControls *area = nullptr;

	explicit Window(int height)
	{
		QVBoxLayout *rows = new QVBoxLayout(controls);
		rows->setContentsMargins(0, 0, 0, 0);
		rows->setSpacing(0);
		for (int i = 0; i < kRows; i++) {
			QWidget *row = new QWidget;
			row->setFixedHeight(kRow);
			row->setMinimumWidth(200);
			rows->addWidget(row);
		}
		extra->setFixedHeight(kExtra);
		extra->hide();
		rows->addWidget(extra);

		QWidget *container = new QWidget;
		QVBoxLayout *layout = new QVBoxLayout(container);
		preview->setMinimumSize(180, 120);
		preview->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Expanding);
		layout->addWidget(preview, 1);
		area = new ShrinkableControls(controls);
		layout->addWidget(area);

		QDockWidget *dock = new QDockWidget("Canvas", &main);
		dock->setWidget(container);
		main.addDockWidget(Qt::RightDockWidgetArea, dock);
		main.resize(800, height);
		main.show();
		settle();
	}

	bool scrolls() const { return area->verticalScrollBar()->maximum() > 0; }
};

void test_low_window()
{
	Window w(300);
	check(w.main.height() == 300, "the controls do not make a low window higher");
	check(w.scrolls(), "the controls scroll in a low window");
	check(w.preview->height() >= 120, "the preview keeps its least height");
}

void test_enough_room()
{
	Window w(700);
	check(w.area->height() == kRow * kRows, "with enough room the controls have their full height");
	check(!w.scrolls(), "with enough room nothing scrolls");
	check(w.preview->height() > 300, "the preview gets the rest");
}

void test_section_shown()
{
	Window w(500);
	w.extra->show();
	settle();
	check(w.main.height() == 500, "a section that is shown does not make the window higher");
	check(w.scrolls(), "the controls scroll when a section is shown");
	check(w.area->height() > kRow * kRows / 2, "the controls keep a usable height");

	w.extra->hide();
	settle();
	check(!w.scrolls(), "nothing scrolls when the section is hidden again");
}

void test_width()
{
	Window w(300);
	check(w.area->viewport()->width() >= w.controls->minimumSizeHint().width(),
	      "no control is cut off at the side by the scroll bar");
}

} // namespace

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	test_low_window();
	test_enough_room();
	test_section_shown();
	test_width();

	std::printf("shrinkable controls: %d failures\n", failures);
	return failures ? 1 : 0;
}
