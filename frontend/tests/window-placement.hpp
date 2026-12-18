#pragma once

#include "frontend/utility/window-placement.hpp"

namespace window_placement_tests {
static const QList<QRect> screens = {{0, 0, 1463, 823}, {1463, 0, 2560, 1440}, {150, 823, 1313, 739}};

static void oversized_on_fractional_screen(void **)
{
	const QRect fitted = FitWindowToScreens({150, 823, 2400, 1300}, screens, {1500, 100});
	assert_true(fitted == screens[2]);
}

static void missing_screen_uses_cursor(void **)
{
	const QRect fitted = FitWindowToScreens({9000, 9000, 900, 600}, screens, {200, 900});
	assert_true(screens[2].contains(fitted));
	assert_true(fitted.size() == QSize(900, 600));
}

static void visible_rect_is_unchanged(void **)
{
	const QRect rect(1600, 100, 900, 600);
	assert_true(FitWindowToScreens(rect, screens, {200, 900}) == rect);
}

static void overlap_wins_over_cursor(void **)
{
	const QRect fitted = FitWindowToScreens({1400, 100, 1000, 600}, screens, {200, 900});
	assert_true(screens[1].contains(fitted));
}

static void no_cursor_screen_uses_primary(void **)
{
	assert_true(screens[0].contains(FitWindowToScreens({9000, 9000, 900, 600}, screens, {-500, -500})));
}

static void no_screens_preserves_geometry(void **)
{
	const QRect rect(100, 100, 900, 600);
	assert_true(FitWindowToScreens(rect, {}, {}) == rect);
}

static void hidden_window_and_dialog_fit_before_show(void **)
{
	QWidget &main = *w;
	QWidget &dialog = *new QWidget(w, Qt::Dialog);
	main.setGeometry(9000, 9000, 2400, 1300);
	dialog.setGeometry(9500, 9500, 1000, 900);
	FitWindowToCurrentScreens(&main);
	FitWindowToCurrentScreens(&dialog);
	main.show();
	dialog.show();
	QApplication::processEvents();
	assert_true(QGuiApplication::primaryScreen()->availableGeometry().contains(main.frameGeometry()));
	assert_true(QGuiApplication::primaryScreen()->availableGeometry().contains(dialog.frameGeometry()));
}

static void screen_changes_refit_only_visible_windows(void **)
{
	WatchWindowScreenGeometry(w);
	w->show();
	w->setGeometry(9000, 9000, 2400, 1300);
	QScreen *screen = QGuiApplication::primaryScreen();
	QMetaObject::invokeMethod(screen, "availableGeometryChanged", Qt::DirectConnection,
				  Q_ARG(QRect, screen->availableGeometry()));
	assert_true(screen->availableGeometry().contains(w->frameGeometry()));
	w->setGeometry(9000, 9000, 2400, 1300);
	QMetaObject::invokeMethod(qGuiApp, "screenRemoved", Qt::DirectConnection, Q_ARG(QScreen *, screen));
	QApplication::processEvents();
	assert_true(screen->availableGeometry().contains(w->frameGeometry()));
	w->hide();
	w->move(9000, 9000);
	const QRect hidden = w->geometry();
	QMetaObject::invokeMethod(screen, "availableGeometryChanged", Qt::DirectConnection,
				  Q_ARG(QRect, screen->availableGeometry()));
	assert_true(w->geometry() == hidden);
}

inline int run()
{
	const CMUnitTest tests[] = {
		cmocka_unit_test(oversized_on_fractional_screen),
		cmocka_unit_test(missing_screen_uses_cursor),
		cmocka_unit_test(visible_rect_is_unchanged),
		cmocka_unit_test(overlap_wins_over_cursor),
		cmocka_unit_test(no_cursor_screen_uses_primary),
		cmocka_unit_test(no_screens_preserves_geometry),
		cmocka_unit_test_setup_teardown(hidden_window_and_dialog_fit_before_show, setup, teardown),
		cmocka_unit_test_setup_teardown(screen_changes_refit_only_visible_windows, setup, teardown),
	};
	return cmocka_run_group_tests_name("window_placement", tests, nullptr, nullptr);
}
} // namespace window_placement_tests
