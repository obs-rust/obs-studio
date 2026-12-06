/* A right click on the shared spin boxes is a context-menu click, not a drag
 * (obsproject/obs-studio#14159, corrected by #14248; obs-rust/obs-studio#6175).
 *
 * OBS::SpinBox and OBS::DoubleSpinBox forward a press that lands in the border
 * of the box (outside the line edit, outside the step buttons) to the line
 * edit, so a drag anywhere in the box selects text. The style probe only told
 * the step buttons apart; it ignored which button was pressed, so a right
 * press also entered that drag path instead of reaching QSpinBox /
 * QDoubleSpinBox. Both classes now hand every non-left button to the base
 * class before the style probe and the drag path.
 *
 * The chord case pins #14248: a left press while the right button is also
 * down is still a left press, so it must still drag. Guarding on buttons()
 * instead of button() rejected it.
 *
 * Runs the real shared/qt/obs-spinbox unity group on Qt's offscreen platform,
 * so it needs Qt Widgets and Qt Test but no display. */

#include <QApplication>
#include <QCoreApplication>
#include <QDoubleSpinBox>
#include <QEvent>
#include <QLineEdit>
#include <QMouseEvent>
#include <QObject>
#include <QPoint>
#include <QRect>
#include <QSpinBox>
#include <QStyle>
#include <QStyleOptionSpinBox>
#include <QTest>
#include <QWidget>

#include "shared/qt/obs-spinbox/DoubleSpinBox.hpp"
#include "shared/qt/obs-spinbox/SpinBox.hpp"

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

/* initStyleOption() is protected, so a probe exposes the step-button
 * rectangles: the drag point below must not be one of them. */
class SpinBoxProbe : public OBS::SpinBox {
public:
	using OBS::SpinBox::SpinBox;

	bool over_step_buttons(const QPoint &pos)
	{
		QStyleOptionSpinBox opt;
		initStyleOption(&opt);
		return style()->subControlRect(QStyle::CC_SpinBox, &opt, QStyle::SC_SpinBoxUp, this).contains(pos) ||
		       style()->subControlRect(QStyle::CC_SpinBox, &opt, QStyle::SC_SpinBoxDown, this).contains(pos);
	}
};

class DoubleSpinBoxProbe : public OBS::DoubleSpinBox {
public:
	using OBS::DoubleSpinBox::DoubleSpinBox;

	bool over_step_buttons(const QPoint &pos)
	{
		QStyleOptionSpinBox opt;
		initStyleOption(&opt);
		return style()->subControlRect(QStyle::CC_SpinBox, &opt, QStyle::SC_SpinBoxUp, this).contains(pos) ||
		       style()->subControlRect(QStyle::CC_SpinBox, &opt, QStyle::SC_SpinBoxDown, this).contains(pos);
	}
};

/* Records the presses the spin box sends to its line edit. For the drag point
 * below that is the drag path and only the drag path, so a press here is the
 * observable difference between the two handlers. */
class ForwardedPresses : public QObject {
public:
	int count = 0;
	Qt::MouseButton button = Qt::NoButton;
	Qt::MouseButtons buttons = Qt::NoButton;

protected:
	bool eventFilter(QObject *watched, QEvent *event) override
	{
		if (event->type() == QEvent::MouseButtonPress) {
			auto *press = static_cast<QMouseEvent *>(event);
			++count;
			button = press->button();
			buttons = press->buttons();
		}
		return QObject::eventFilter(watched, event);
	}
};

/* A point inside the spin box, away from the line edit and the step buttons.
 * The custom press handler forwards a press there to the line edit. */
template<typename Box> static QPoint drag_point(Box &box)
{
	auto *edit = box.template findChild<QLineEdit *>();
	assert_non_null(edit);
	const QRect editRect = edit->geometry();
	for (int y = 0; y < box.height(); ++y) {
		for (int x = 0; x < box.width(); ++x) {
			const QPoint pos(x, y);
			if (!editRect.contains(pos) && !box.over_step_buttons(pos)) {
				return pos;
			}
		}
	}
	fail_msg("the spin box has no area outside its line edit and step buttons");
	return QPoint();
}

/* Returns the event's accepted state, which is how the test tells the base
 * handler (it ignores non-left presses) from the drag path (it accepts). */
static bool press(QWidget &box, const QPoint &pos, Qt::MouseButton button, Qt::MouseButtons buttons)
{
	QMouseEvent event(QEvent::MouseButtonPress, QPointF(pos), QPointF(box.mapToGlobal(pos)), button, buttons,
			  Qt::NoModifier);
	event.ignore();
	QCoreApplication::sendEvent(&box, &event);
	return event.isAccepted();
}

template<typename Box> static void prepare(Box &box, ForwardedPresses &forwarded)
{
	box.resize(200, 40);
	box.show();
	QTest::qWait(10);
	auto *edit = box.template findChild<QLineEdit *>();
	assert_non_null(edit);
	edit->installEventFilter(&forwarded);
}

template<typename Box> static void right_press_reaches_the_base(void **)
{
	Box box;
	ForwardedPresses forwarded;
	prepare(box, forwarded);

	const bool accepted = press(box, drag_point(box), Qt::RightButton, Qt::RightButton);

	/* QSpinBox/QDoubleSpinBox ignore a non-left press, so an ignored event
	 * that never reached the line edit shows the base handler got it. The
	 * drag path would have accepted it and forwarded it. */
	assert_int_equal(forwarded.count, 0);
	assert_false(accepted);
}

template<typename Box> static void left_press_drags(void **)
{
	Box box;
	ForwardedPresses forwarded;
	prepare(box, forwarded);

	const bool accepted = press(box, drag_point(box), Qt::LeftButton, Qt::LeftButton);

	assert_int_equal(forwarded.count, 1);
	assert_int_equal((int)forwarded.button, (int)Qt::LeftButton);
	assert_int_equal((int)forwarded.buttons, (int)Qt::LeftButton);
	assert_true(accepted);
}

/* #14248: the left button still drags while the right button is held. */
template<typename Box> static void left_right_chord_drags(void **)
{
	Box box;
	ForwardedPresses forwarded;
	prepare(box, forwarded);

	const bool accepted = press(box, drag_point(box), Qt::LeftButton, Qt::LeftButton | Qt::RightButton);

	assert_int_equal(forwarded.count, 1);
	assert_int_equal((int)forwarded.button, (int)Qt::LeftButton);
	assert_int_equal((int)forwarded.buttons, (int)(Qt::LeftButton | Qt::RightButton));
	assert_true(accepted);
}

static void spin_box_right_press_reaches_the_base(void **state)
{
	right_press_reaches_the_base<SpinBoxProbe>(state);
}

static void double_spin_box_right_press_reaches_the_base(void **state)
{
	right_press_reaches_the_base<DoubleSpinBoxProbe>(state);
}

static void spin_box_left_press_drags(void **state)
{
	left_press_drags<SpinBoxProbe>(state);
}

static void double_spin_box_left_press_drags(void **state)
{
	left_press_drags<DoubleSpinBoxProbe>(state);
}

static void spin_box_left_right_chord_drags(void **state)
{
	left_right_chord_drags<SpinBoxProbe>(state);
}

static void double_spin_box_left_right_chord_drags(void **state)
{
	left_right_chord_drags<DoubleSpinBoxProbe>(state);
}

int main(int argc, char **argv)
{
#ifdef _WIN32
	/* The Windows Qt from obs-deps ships no qoffscreen.dll (no FreeType). */
	qputenv("QT_QPA_PLATFORM", "minimal");
#else
	qputenv("QT_QPA_PLATFORM", "offscreen");
#endif
	QApplication app(argc, argv);

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(spin_box_right_press_reaches_the_base),
		cmocka_unit_test(double_spin_box_right_press_reaches_the_base),
		cmocka_unit_test(spin_box_left_press_drags),
		cmocka_unit_test(double_spin_box_left_press_drags),
		cmocka_unit_test(spin_box_left_right_chord_drags),
		cmocka_unit_test(double_spin_box_left_right_chord_drags),
	};
	if (argc > 1) {
		cmocka_set_test_filter(argv[1]);
	}
	return cmocka_run_group_tests(tests, NULL, NULL);
}
