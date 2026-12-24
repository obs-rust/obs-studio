/* The window of a native child, such as a preview, follows when only a
 * container around it moves (#7665). Qt does not do that itself. */
#include "../utility/NativeChildPosition.hpp"

#include <QApplication>
#include <QEventLoop>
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

void settle()
{
	QEventLoop loop;
	QTimer::singleShot(50, &loop, &QEventLoop::quit);
	loop.exec();
}

QWidget *place(QWidget *parent, int x, int y, int size)
{
	QWidget *widget = new QWidget(parent);
	widget->setGeometry(x, y, size, size);
	return widget;
}

struct Tree {
	QWidget main;
	QWidget *dock = nullptr;
	QWidget *container = nullptr;
	QWidget *preview = nullptr;

	Tree()
	{
		main.resize(600, 600);
		dock = place(&main, 10, 10, 300);
		container = place(dock, 5, 5, 290);
		preview = place(container, 3, 3, 100);
		/* As OBSQTDisplay. */
		preview->setAttribute(Qt::WA_DontCreateNativeAncestors);
		preview->setAttribute(Qt::WA_NativeWindow);
		new NativeChildPosition(preview);
		main.show();
		settle();
	}

	bool in_place(QWidget *top)
	{
		settle();
		return preview->windowHandle()->position() == preview->mapTo(top, QPoint(0, 0));
	}
};

void test_containers()
{
	Tree t;
	check(t.in_place(&t.main), "the window starts at its widget");

	t.dock->move(10, 200);
	check(t.in_place(&t.main), "the window follows a dock that moves");

	t.container->move(8, 30);
	check(t.in_place(&t.main), "the window follows a container that moves inside the dock");

	t.preview->move(20, 20);
	check(t.in_place(&t.main), "the window follows its own widget");
}

/* A dock that floats has its own window, and gets a new parent when it is
 * docked again. */
void test_reparent()
{
	Tree t;
	QWidget *splitter = place(&t.main, 40, 50, 400);
	splitter->show();

	t.dock->setParent(splitter);
	t.dock->show();
	splitter->move(60, 90);
	check(t.in_place(&t.main), "the window follows a container it got later");

	t.dock->setParent(nullptr);
	t.dock->show();
	settle();
	t.container->move(12, 40);
	check(t.in_place(t.dock), "the window follows inside a floating dock");
}

} // namespace

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	test_containers();
	test_reparent();

	std::printf("native child position: %d failures\n", failures);
	return failures ? 1 : 0;
}
