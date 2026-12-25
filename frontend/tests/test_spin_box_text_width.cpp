/* A themed spin box keeps room for its text when its layout is squeezed to
 * its minimum size (obs-rust/obs-studio#7798).
 *
 * The theme's `min-width` on QSpinBox makes the style sheet set an explicit
 * minimum width. A layout then uses it instead of the spin box's own
 * minimumSizeHint(), which fits its longest number, so at the main window's
 * minimum size the transition Duration showed "300 r" for "300 ms". */
#include "../utility/SpinBoxTextWidth.hpp"

#include <QApplication>
#include <QHBoxLayout>
#include <QLabel>
#include <QSpinBox>
#include <QStyle>
#include <QStyleOptionSpinBox>

#include <cstdio>

static int failures;

static void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

/* The QSpinBox rules of frontend/data/themes/Yami.obt, resolved at the
 * default density (obsPadding 4) and font scale (10). */
static const char *const yamiSpinBox = R"(
QSpinBox {
	border: 1px solid #3c404b;
	border-radius: 4px;
	padding: 4px 8px;
	padding-right: 2px;
	height: 22px;
	max-height: 22px;
	min-width: %1px;
}
QSpinBox::up-button {
	subcontrol-origin: padding;
	subcontrol-position: top right;
	width: 22px;
	height: 14px;
}
QSpinBox::down-button {
	subcontrol-origin: padding;
	subcontrol-position: bottom right;
	width: 22px;
	height: 14px;
}
)";

static void settle()
{
	/* Twice: a fit queued while the first batch runs lands in the second. */
	QCoreApplication::processEvents();
	QCoreApplication::processEvents();
}

/* The Scene Transitions dock's Duration row: a label and the spin box. */
struct DurationRow {
	QWidget row;
	QSpinBox *duration;

	DurationRow() : duration(new QSpinBox)
	{
		QHBoxLayout *layout = new QHBoxLayout(&row);
		layout->setSpacing(4);
		layout->addWidget(new QLabel("Duration"));
		duration->setSuffix(" ms");
		duration->setRange(50, 20000);
		duration->setSingleStep(50);
		duration->setValue(300);
		layout->addWidget(duration);
		row.show();
		settle();
	}

	void squeeze()
	{
		row.resize(row.minimumSizeHint());
		settle();
	}
};

static int editFieldWidth(QSpinBox *box)
{
	QStyleOptionSpinBox option;
	option.initFrom(box);
	option.rect = box->rect();
	option.subControls = QStyle::SC_All;
	option.frame = box->hasFrame();
	option.buttonSymbols = box->buttonSymbols();
	return box->style()->subControlRect(QStyle::CC_SpinBox, &option, QStyle::SC_SpinBoxEditField, box).width();
}

static bool textFits(QSpinBox *box)
{
	const int need = box->fontMetrics().horizontalAdvance(box->text());
	const int have = editFieldWidth(box);
	if (have < need) {
		std::fprintf(stderr, "  '%s': edit field %d px, text %d px (spin box %d px, minimum %d, hint %d)\n",
			     qPrintable(box->text()), have, need, box->width(), box->minimumWidth(),
			     box->minimumSizeHint().width());
	}
	return have >= need;
}

/* Qt's own minimum for a spin box fits its longest number and prefix. The
 * theme must not make the spin box narrower than that. Both sides scale with
 * the font, so this holds whatever font the test machine has. */
static bool atLeastQtMinimum(QSpinBox *box)
{
	const int hint = box->minimumSizeHint().width();
	if (box->width() < hint) {
		std::fprintf(stderr, "  spin box %d px, Qt's minimum %d px (explicit minimum %d)\n", box->width(), hint,
			     box->minimumWidth());
	}
	return box->width() >= hint;
}

static void test_duration_fits_at_minimum_size(QApplication &app)
{
	app.setStyleSheet(QString(yamiSpinBox).arg(55));
	DurationRow row;
	row.squeeze();
	check(textFits(row.duration), "the Duration spin box shows 300 ms at its row's minimum size");
	check(atLeastQtMinimum(row.duration),
	      "the Duration spin box keeps Qt's minimum width at its row's minimum size");
}

/* A theme switch repolishes every widget, and the style sheet sets its own
 * minimum width again. */
static void test_duration_fits_after_theme_change(QApplication &app)
{
	app.setStyleSheet(QString(yamiSpinBox).arg(55));
	DurationRow row;
	app.setStyleSheet(QString(yamiSpinBox).arg(50));
	settle();
	row.squeeze();
	check(textFits(row.duration), "the Duration spin box shows 300 ms after a theme change");
	check(atLeastQtMinimum(row.duration), "the Duration spin box keeps Qt's minimum width after a theme change");
}

/* Without a theme the layout already uses the size hint: no explicit minimum
 * is added. */
static void test_no_minimum_without_theme(QApplication &app)
{
	app.setStyleSheet(QString());
	QSpinBox box;
	box.setSuffix(" ms");
	box.setRange(50, 20000);
	box.show();
	settle();
	check(box.minimumWidth() == 0, "an unthemed spin box gets no explicit minimum width");
}

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);
	app.installEventFilter(new SpinBoxTextWidth(&app));

	test_duration_fits_at_minimum_size(app);
	test_duration_fits_after_theme_change(app);
	test_no_minimum_without_theme(app);

	if (failures) {
		std::fprintf(stderr, "%d check(s) failed\n", failures);
		return 1;
	}
	std::printf("all spin box text width checks passed\n");
	return 0;
}
