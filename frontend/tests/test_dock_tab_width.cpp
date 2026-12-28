/* Two docks in one tab group both show their tab in a dock at its minimum
 * width (obs-rust/obs-studio#7798). The theme's minimum width made the tabs
 * wider than the dock, and Qt scrolled them: "es" and two arrows. Uses the
 * tab rules of the real theme. */
#include <QApplication>
#include <QDockWidget>
#include <QEventLoop>
#include <QFile>
#include <QFont>
#include <QFontDatabase>
#include <QMainWindow>
#include <QRegularExpression>
#include <QTabBar>
#include <QTimer>
#include <QToolButton>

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

/* The theme's rules for the tabs of a QTabBar, in their order. `padding` is the
 * space at the left and right of a tab's name: 18 px at the widest of the four
 * densities, 16 px at the others. The other variables do not change a width.
 * The size of the names is the theme's --font_small at the default font. */
QString tabRules(int padding)
{
	QFile file(QStringLiteral(YAMI_THEME));
	if (!file.open(QFile::ReadOnly | QFile::Text)) {
		return {};
	}
	const QString theme = QString::fromUtf8(file.readAll());
	static const QRegularExpression rule(QStringLiteral("^[^\\n{}]*QTabBar::tab[^{}]*\\{[^}]*\\}"),
					     QRegularExpression::MultilineOption);
	QString rules = QStringLiteral("QTabBar { font-size: 8pt; }\n");
	for (auto it = rule.globalMatch(theme); it.hasNext();) {
		rules += it.next().captured() + QLatin1Char('\n');
	}
	rules.replace(QStringLiteral("var(--tab_padding_base)"), QStringLiteral("5px"));
	rules.replace(QStringLiteral("var(--tab_padding_large)"), QStringLiteral("%1px").arg(padding));
	static const QRegularExpression color(QStringLiteral("var\\(--[a-z_]+\\)"));
	rules.replace(color, QStringLiteral("#3c404b"));
	return rules;
}

constexpr int DOCK_MIN_WIDTH = 150;

struct Window {
	QMainWindow main;
	QTabBar *bar = nullptr;

	explicit Window(const QStringList &names)
	{
		main.setCentralWidget(new QWidget);
		QDockWidget *first = nullptr;
		for (const QString &name : names) {
			auto *dock = new QDockWidget(name);
			auto *contents = new QWidget;
			contents->setMinimumWidth(DOCK_MIN_WIDTH);
			dock->setWidget(contents);
			main.addDockWidget(Qt::LeftDockWidgetArea, dock);
			if (first) {
				main.tabifyDockWidget(first, dock);
			} else {
				first = dock;
			}
		}
		main.resize(900, 500);
		main.show();
		settle();
		main.resizeDocks({first}, {DOCK_MIN_WIDTH}, Qt::Horizontal);
		settle();
		for (QTabBar *candidate : main.findChildren<QTabBar *>(Qt::FindDirectChildrenOnly)) {
			if (candidate->isVisible()) {
				bar = candidate;
			}
		}
	}

	bool scrolls() const
	{
		for (const QToolButton *button : bar->findChildren<QToolButton *>()) {
			if (button->isVisible()) {
				return true;
			}
		}
		return false;
	}
};

void test_two_tabs(QApplication &app)
{
	for (const int padding : {16, 18}) {
		const QString rules = tabRules(padding);
		check(rules.contains(QStringLiteral("min-width")), "the theme has rules for tabs");
		app.setStyleSheet(rules);
		Window w({QStringLiteral("Scenes"), QStringLiteral("Sources")});
		if (!w.bar) {
			check(false, "the docks have a tab bar");
			continue;
		}
		check(w.bar->width() == DOCK_MIN_WIDTH, "the dock is at its minimum width");
		check(!w.scrolls(), "two tabs need no arrows");
		check(w.bar->tabRect(0).left() >= 0 && w.bar->tabRect(1).right() < w.bar->width(),
		      "both tabs are inside the dock");
	}
}

/* More tabs than fit are reached with the arrows, as before: they must not
 * make the dock, and with it the window's minimum size, wider. */
void test_many_tabs(QApplication &app)
{
	app.setStyleSheet(tabRules(16));
	Window w({QStringLiteral("Scenes"), QStringLiteral("Sources"), QStringLiteral("Audio Mixer"),
		  QStringLiteral("Scene Transitions"), QStringLiteral("Controls"), QStringLiteral("Stats")});
	if (!w.bar) {
		check(false, "the docks have a tab bar");
		return;
	}
	check(w.bar->width() == DOCK_MIN_WIDTH, "many tabs do not make the dock wider");
	check(w.scrolls(), "many tabs have arrows");
}

} // namespace

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);
	/* The font that OBS brings, so the width of a name is the same on every
	 * machine. */
	check(QFontDatabase::addApplicationFont(QStringLiteral(OBS_FONT)) >= 0, "the font of OBS loads");
	app.setFont(QFont(QStringLiteral("Open Sans"), 10));

	test_two_tabs(app);
	test_many_tabs(app);

	std::printf("dock tab width: %d failures\n", failures);
	return failures ? 1 : 0;
}
