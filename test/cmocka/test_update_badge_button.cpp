/* Qt offscreen widget test for UpdateBadgeButton (#6911):
 * Verifies hidden default with 0 idle timers (#1273/#6578), visibility and
 * animation activation on update available, timer pause on hideEvent /
 * minimized window / reduced motion, click signal, and clear on skip. */

#include <QApplication>
#include <QPixmap>
#include <QTest>
#include <QVBoxLayout>
#include <QWidget>

#include "components/UpdateBadgeButton.hpp"

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

struct Fixture {
	QWidget *window = nullptr;
	UpdateBadgeButton *badge = nullptr;
};

static int setup(void **state)
{
	auto *f = new Fixture;
	f->window = new QWidget();
	auto *layout = new QVBoxLayout(f->window);
	f->badge = new UpdateBadgeButton(f->window);
	layout->addWidget(f->badge);
	*state = f;
	return 0;
}

static int teardown(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	delete f->window;
	delete f;
	*state = nullptr;
	QCoreApplication::processEvents();
	return 0;
}

static void hidden_with_zero_timers_by_default(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	f->window->show();
	QCoreApplication::processEvents();

	assert_false(f->badge->IsUpdateAvailable());
	assert_true(f->badge->isHidden());
	assert_false(f->badge->IsAnimating());
}

static void shows_and_animates_when_update_available(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	f->window->show();
	QCoreApplication::processEvents();

	f->badge->SetUpdateAvailable("Update Available (v1.0.2)",
				     "Current: 1.0.0\nAvailable: 1.0.2 (Stable)\nClick to update",
				     "Update Available (v1.0.2)");
	QCoreApplication::processEvents();

	assert_true(f->badge->IsUpdateAvailable());
	assert_false(f->badge->isHidden());
	assert_true(f->badge->isVisible());
	assert_true(f->badge->text().contains("1.0.2"));
	assert_true(f->badge->toolTip().contains("1.0.0"));
	assert_true(f->badge->accessibleName().contains("1.0.2"));
	assert_true(f->badge->IsAnimating());

	// Exercise paintEvent in animated mode.
	QPixmap rendered = f->badge->grab();
	assert_false(rendered.isNull());
}

static void pauses_timer_on_hide_and_resumes_on_show(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	f->window->show();
	f->badge->SetUpdateAvailable("Update Available (v1.0.2)", "tooltip", "Update Available (v1.0.2)");
	QCoreApplication::processEvents();
	assert_true(f->badge->IsAnimating());

	f->window->hide();
	QCoreApplication::processEvents();
	assert_false(f->badge->IsAnimating());

	f->window->show();
	QCoreApplication::processEvents();
	assert_true(f->badge->IsAnimating());
}

static void pauses_timer_when_window_minimized(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	f->window->show();
	f->badge->SetUpdateAvailable("Update Available (v1.0.2)", "tooltip", "Update Available (v1.0.2)");
	QCoreApplication::processEvents();
	assert_true(f->badge->IsAnimating());

	f->window->setWindowState(Qt::WindowMinimized);
	QCoreApplication::processEvents();
	assert_false(f->badge->IsAnimating());

	f->window->setWindowState(Qt::WindowNoState);
	QCoreApplication::processEvents();
	assert_true(f->badge->IsAnimating());
}

static void pauses_timer_under_reduced_motion(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	f->window->show();
	f->badge->SetUpdateAvailable("Update Available (v1.0.2)", "tooltip", "Update Available (v1.0.2)");
	QCoreApplication::processEvents();
	assert_true(f->badge->IsAnimating());

	f->badge->SetReducedMotion(true);
	QCoreApplication::processEvents();
	assert_true(f->badge->isVisible());
	assert_false(f->badge->IsAnimating());

	// Exercise paintEvent in static reduced-motion mode.
	QPixmap rendered = f->badge->grab();
	assert_false(rendered.isNull());
}

static void clears_and_stops_timer_on_skip(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	f->window->show();
	int clicks = 0;
	QObject::connect(f->badge, &QPushButton::clicked, [&clicks]() { clicks++; });

	f->badge->SetUpdateAvailable("Update Available (v1.0.2)", "tooltip", "Update Available (v1.0.2)");
	QCoreApplication::processEvents();
	assert_true(f->badge->IsAnimating());

	QTest::mouseClick(f->badge, Qt::LeftButton);
	assert_int_equal(clicks, 1);

	f->badge->ClearUpdateAvailable();
	QCoreApplication::processEvents();
	assert_false(f->badge->IsUpdateAvailable());
	assert_true(f->badge->isHidden());
	assert_false(f->badge->IsAnimating());
}

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(hidden_with_zero_timers_by_default, setup, teardown),
		cmocka_unit_test_setup_teardown(shows_and_animates_when_update_available, setup, teardown),
		cmocka_unit_test_setup_teardown(pauses_timer_on_hide_and_resumes_on_show, setup, teardown),
		cmocka_unit_test_setup_teardown(pauses_timer_when_window_minimized, setup, teardown),
		cmocka_unit_test_setup_teardown(pauses_timer_under_reduced_motion, setup, teardown),
		cmocka_unit_test_setup_teardown(clears_and_stops_timer_on_skip, setup, teardown),
	};
	if (argc > 1) {
		cmocka_set_test_filter(argv[1]);
	}
	return cmocka_run_group_tests(tests, NULL, NULL);
}
