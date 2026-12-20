/* The Studio Mode transition controls (#4842): the column of the landscape
 * layout stays as it was, and the portrait layout gets one row that wraps
 * when the window is too narrow for it. */
#include "../components/TransitionControls.hpp"

#include <QApplication>
#include <QVBoxLayout>

#include <cstdio>
#include <vector>

static int failures;

static void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

/* The central area of the main window in Studio Mode: the controls between
 * two previews that take all the space they can get. */
struct Window {
	QWidget area;
	QVBoxLayout *layout;
	QWidget *program;
	QWidget *preview;
	QSlider *tBar;
	TransitionControls *controls;

	explicit Window(int width)
		: layout(new QVBoxLayout(&area)),
		  program(new QWidget),
		  preview(new QWidget),
		  tBar(new QSlider(Qt::Horizontal)),
		  controls(new TransitionControls("Transition", "Quick Transitions", tBar))
	{
		layout->setContentsMargins(0, 0, 0, 0);
		for (QWidget *display : {program, preview}) {
			display->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Expanding);
		}
		layout->addWidget(program);
		layout->addWidget(controls);
		layout->addWidget(preview);
		layout->setAlignment(controls, Qt::AlignCenter);
		area.resize(width, 900);
		area.show();
	}

	QPushButton *quick(const char *name)
	{
		QPushButton *button = new QPushButton(name);
		controls->AddQuickTransition(button);
		return button;
	}

	void settle()
	{
		QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
		QCoreApplication::processEvents();
		layout->activate();
	}
};

static bool reachable(const Window &w, const std::vector<QWidget *> &widgets)
{
	for (QWidget *widget : widgets) {
		if (!widget->isVisible() || widget->width() < widget->minimumSizeHint().width() ||
		    !w.controls->rect().contains(widget->geometry())) {
			return false;
		}
	}
	return true;
}

static bool one_row(const std::vector<QWidget *> &widgets)
{
	for (size_t i = 1; i < widgets.size(); i++) {
		const QRect before = widgets[i - 1]->geometry();
		const QRect now = widgets[i]->geometry();
		if (now.left() <= before.right() || qAbs(now.center().y() - before.center().y()) > 1) {
			return false;
		}
	}
	return true;
}

static bool below_each_other(const std::vector<QWidget *> &widgets)
{
	for (size_t i = 1; i < widgets.size(); i++) {
		if (widgets[i]->geometry().top() <= widgets[i - 1]->geometry().bottom()) {
			return false;
		}
	}
	return true;
}

static std::vector<QRect> rects(const std::vector<QWidget *> &widgets)
{
	std::vector<QRect> all;
	for (QWidget *widget : widgets) {
		all.push_back(widget->geometry());
	}
	return all;
}

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	Window w(1200);
	TransitionControls *c = w.controls;
	QPushButton *cut = w.quick("Cut");
	QPushButton *fade = w.quick("Fade (300ms)");
	QPushButton *black = w.quick("Fade to Black (300ms)");
	w.settle();

	/* Landscape: the column. */
	const std::vector<QWidget *> column = {c->TransitionButton(), c->AddButton(), cut, fade, black, w.tBar};
	check(below_each_other(column), "landscape shows the controls below each other");
	check(one_row({c->TransitionButton(), c->ConfigButton()}), "the menu is next to the Transition button");
	const std::vector<QRect> columnRects = rects(column);
	const int columnHeight = c->height();
	const int columnProgram = w.program->height();

	/* Portrait: one row, and the previews get the height. */
	w.tBar->setValue(40);
	c->SetPortrait(true);
	w.settle();
	std::vector<QWidget *> row = {
		c->TransitionButton(), c->ConfigButton(), cut, fade, black, c->AddButton(), w.tBar};
	check(one_row(row), "portrait shows one row");
	check(reachable(w, row), "portrait shows every control");
	check(c->height() * 2 < columnHeight, "the row takes less than half of the column's height");
	check(w.program->height() > columnProgram, "the program gets more height");
	check(w.tBar->value() == 40, "the T-bar keeps its value");
	check(!c->AddButton()->toolTip().isEmpty(), "the add button says what it adds");
	const int rowHeight = c->height();

	/* A quick transition added and removed in portrait. */
	QPushButton *stinger = w.quick("Stinger");
	w.settle();
	row.insert(row.begin() + 5, stinger);
	check(one_row(row) && reachable(w, row), "a new quick transition goes after the others");
	stinger->deleteLater();
	w.settle();
	row.erase(row.begin() + 5);
	check(one_row(row) && reachable(w, row), "a removed quick transition leaves the row");

	/* Too narrow for one row: it wraps, and nothing is out of reach. */
	w.area.resize(260, 900);
	w.settle();
	check(w.area.width() == 260, "the row does not keep the window wide");
	check(c->height() > rowHeight, "a narrow window wraps the row");
	check(reachable(w, row), "a narrow window shows every control");
	w.area.resize(1200, 900);
	w.settle();
	check(one_row(row) && c->height() == rowHeight, "a wide window shows one row again");

	/* Only the quick transitions follow the transition state. */
	c->SetQuickTransitionsEnabled(false);
	check(!cut->isEnabled() && !black->isEnabled(), "the quick transitions are off");
	check(c->AddButton()->isEnabled() && w.tBar->isEnabled(), "the other controls stay on");
	c->SetQuickTransitionsEnabled(true);
	check(cut->isEnabled(), "the quick transitions are on again");

	/* Back to landscape: the same column. */
	c->SetPortrait(false);
	w.settle();
	check(rects(column) == columnRects, "landscape is the same column again");
	check(c->height() == columnHeight, "the column has its height again");

	if (failures == 0) {
		std::puts("transition controls: passed");
	}
	return failures != 0;
}
