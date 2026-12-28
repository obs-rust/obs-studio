/* A native preview inside a dock is hidden while the dock is behind another
 * tab or closed (#7665): on Wayland it would stay on top of the dock in
 * front. */
#include "../utility/HideWithDock.hpp"

#include <QApplication>
#include <QEventLoop>
#include <QMainWindow>
#include <QTimer>
#include <QVBoxLayout>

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

struct Window {
	QMainWindow main;
	QDockWidget *front = new QDockWidget("Front", &main);
	QDockWidget *dock = new QDockWidget("Preview", &main);
	QWidget *preview = nullptr;
	QWidget *below = nullptr;

	Window()
	{
		QWidget *container = new QWidget(dock);
		QVBoxLayout *layout = new QVBoxLayout(container);
		preview = new QWidget(container);
		preview->setMinimumSize(180, 240);
		layout->addWidget(preview, 1);
		below = new QWidget(container);
		below->setFixedHeight(20);
		layout->addWidget(below);
		dock->setWidget(container);
		front->setWidget(new QWidget(front));

		main.addDockWidget(Qt::RightDockWidgetArea, front);
		main.addDockWidget(Qt::RightDockWidgetArea, dock);
		main.tabifyDockWidget(front, dock);
		HideWithDock(dock, preview);
		dock->raise();
		main.resize(800, 600);
		main.show();
		settle();
	}

	void raise(QDockWidget *which)
	{
		which->raise();
		settle();
	}
};

void test_tabs()
{
	Window w;
	check(w.preview->isVisible(), "the preview is visible while its dock is in front");
	const int place = w.below->y();

	w.raise(w.front);
	check(!w.preview->isVisible(), "the preview is hidden while its dock is behind another tab");

	w.raise(w.dock);
	check(w.preview->isVisible(), "the preview is back with its dock");
	check(w.below->y() == place, "the widgets below the preview are where they were");
}

void test_close_and_float()
{
	Window w;
	w.dock->close();
	settle();
	check(!w.preview->isVisible(), "the preview is hidden while its dock is closed");

	w.dock->show();
	w.raise(w.dock);
	check(w.preview->isVisible(), "the preview is back when its dock is opened");

	w.raise(w.front);
	w.dock->setFloating(true);
	settle();
	check(w.preview->isVisible(), "the preview is visible in a floating dock");

	w.dock->setFloating(false);
	settle();
	w.raise(w.front);
	check(!w.preview->isVisible(), "the preview is hidden when the dock is behind a tab again");
	w.raise(w.dock);
	check(w.preview->isVisible(), "the preview is back after floating");
}

} // namespace

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	test_tabs();
	test_close_and_float();

	std::printf("hide with dock: %d failures\n", failures);
	return failures ? 1 : 0;
}
