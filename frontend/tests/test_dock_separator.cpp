/* The user can hit the line between two docks, and sees which one the pointer
 * is on (obs-rust/obs-studio#8318). It was 4 logical pixels wide at most, 2
 * at the smallest density, and the System theme had no hover color. Uses the
 * separator rules of the real themes, and drags with mouse events. */
#include <QApplication>
#include <QDockWidget>
#include <QEventLoop>
#include <QFile>
#include <QImage>
#include <QMainWindow>
#include <QMouseEvent>
#include <QRegularExpression>
#include <QTimer>

#include <cstdio>

namespace {

constexpr int MIN_BAND = 6;
int failures = 0;

void check(bool condition, const char *theme, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s: %s\n", theme, what);
		failures++;
	}
}

void settle()
{
	QEventLoop loop;
	QTimer::singleShot(20, &loop, &QEventLoop::quit);
	loop.exec();
}

/* The theme's rules for separators. The variables that they may use have the
 * value of `spacing` pixels, or a color. */
QString separatorRules(const char *path, int spacing)
{
	QFile file(QString::fromUtf8(path));
	if (!file.open(QFile::ReadOnly | QFile::Text)) {
		return {};
	}
	const QString theme = QString::fromUtf8(file.readAll());
	static const QRegularExpression rule(QStringLiteral("^QMainWindow::separator[^{}]*\\{[^}]*\\}"),
					     QRegularExpression::MultilineOption);
	QString rules = QStringLiteral("QMainWindow { background: #1d1f26; }\n");
	for (auto it = rule.globalMatch(theme); it.hasNext();) {
		rules += it.next().captured() + QLatin1Char('\n');
	}
	rules.replace(QStringLiteral("var(--spacing_large)"), QStringLiteral("%1px").arg(spacing));
	static const QRegularExpression color(QStringLiteral("var\\(--[a-z_]+\\)"));
	rules.replace(color, QStringLiteral("#ffffff"));
	return rules;
}

struct Window {
	QMainWindow main;
	QDockWidget *left = new QDockWidget(QStringLiteral("left"));
	QDockWidget *bottom = new QDockWidget(QStringLiteral("bottom"));

	Window()
	{
		main.setCentralWidget(new QWidget);
		for (QDockWidget *dock : {left, bottom}) {
			dock->setWidget(new QWidget);
			dock->setTitleBarWidget(new QWidget);
		}
		main.addDockWidget(Qt::LeftDockWidgetArea, left);
		main.addDockWidget(Qt::BottomDockWidgetArea, bottom);
		main.resize(900, 600);
		main.show();
		reset();
	}

	void reset()
	{
		main.resizeDocks({left}, {300}, Qt::Horizontal);
		main.resizeDocks({bottom}, {200}, Qt::Vertical);
		settle();
	}

	void mouse(QEvent::Type type, QPoint at, Qt::MouseButton button, Qt::MouseButtons buttons)
	{
		QMouseEvent event(type, at, main.mapToGlobal(at), button, buttons, Qt::NoModifier);
		QApplication::sendEvent(&main, &event);
	}

	/* Whether a drag from this point moves an edge by its distance. */
	bool drags(QPoint from, bool vertical)
	{
		reset();
		const int before = vertical ? bottom->height() : left->width();
		const QPoint to = from + (vertical ? QPoint(0, -40) : QPoint(40, 0));
		mouse(QEvent::MouseButtonPress, from, Qt::LeftButton, Qt::LeftButton);
		mouse(QEvent::MouseMove, to, Qt::NoButton, Qt::LeftButton);
		settle();
		mouse(QEvent::MouseButtonRelease, to, Qt::LeftButton, Qt::NoButton);
		settle();
		return (vertical ? bottom->height() : left->width()) - before == 40;
	}

	int band(bool vertical)
	{
		reset();
		const int edge = vertical ? bottom->geometry().top() : left->geometry().right();
		int positions = 0;
		for (int offset = -12; offset <= 12; offset++) {
			positions +=
				drags(vertical ? QPoint(450, edge + offset) : QPoint(edge + offset, 150), vertical);
		}
		return positions;
	}

	/* How many stripes light up when the pointer goes onto the line. */
	int hoverStripes(bool vertical)
	{
		reset();
		const QPoint away(700, 100);
		const QPoint on = vertical ? QPoint(450, bottom->geometry().top() - 2)
					   : QPoint(left->geometry().right() + 2, 150);
		main.setAttribute(Qt::WA_Hover);
		const auto hover = [this](QPoint at, QPoint old) {
			QHoverEvent event(QEvent::HoverMove, at, main.mapToGlobal(at), old);
			QApplication::sendEvent(&main, &event);
			settle();
			return main.grab().toImage();
		};
		const QImage idle = hover(away, away);
		const QImage lit = hover(on, away);
		int stripes = 0;
		bool inside = false;
		for (int offset = -12; offset <= 12; offset++) {
			const QPoint at = on + (vertical ? QPoint(0, offset) : QPoint(offset, 0));
			const bool changed = idle.pixel(at) != lit.pixel(at);
			stripes += changed && !inside;
			inside = changed;
		}
		hover(away, on);
		return stripes;
	}
};

void test_theme(QApplication &app, const char *name, const char *path, int spacing)
{
	app.setStyleSheet(separatorRules(path, spacing));
	Window w;
	for (const bool vertical : {false, true}) {
		const int band = w.band(vertical);
		const int lit = w.hoverStripes(vertical);
		std::printf("%s, spacing %d, %s: %d positions drag, hover lights %d stripes\n", name, spacing,
			    vertical ? "horizontal line" : "vertical line", band, lit);
		check(band >= MIN_BAND, name, "a drag works in a band of at least 6 pixels");
		check(lit == 1, name, "one stripe shows that the pointer is on the line");
	}
}

} // namespace

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	/* the smallest and the largest --spacing_large of the densities */
	for (const int spacing : {2, 4}) {
		test_theme(app, "Yami", YAMI_THEME, spacing);
	}
	test_theme(app, "System", SYSTEM_THEME, 4);

	std::printf("dock separator: %d failures\n", failures);
	return failures ? 1 : 0;
}
