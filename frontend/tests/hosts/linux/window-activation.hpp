#pragma once

/* Optional live mode of test_top_level_windows, built with
 * OBS_TEST_WAYLAND_ACTIVATION and Qt GuiPrivate/Test. Link the platform facade
 * under test and run inside an isolated compositor session. */
#include <qpa/qplatformwindow_p.h>
#include <QTest>

void StorePlatformActivationToken(const QString &token);
bool ActivatePlatformWindow(QWidget *window, const QString &token);

namespace wayland_activation_tests {
static void reserved_token_activates_main_after_dialog(void **)
{
	assert_true(QGuiApplication::platformName().contains("wayland"));
	QWidget donor;
	donor.show();
	assert_true(QTest::qWaitForWindowActive(donor.windowHandle()));
	auto *native = donor.windowHandle()->nativeInterface<QNativeInterface::Private::QWaylandWindow>();
	assert_non_null(native);
	QString token;
	QEventLoop loop;
	QObject::connect(native, &QNativeInterface::Private::QWaylandWindow::xdgActivationTokenCreated, &loop,
			 [&](const QString &value) {
				 token = value;
				 loop.quit();
			 });
	QTimer::singleShot(5000, &loop, &QEventLoop::quit);
	native->requestXdgActivationToken(0);
	loop.exec();
	assert_false(token.isEmpty());
	QWidget main;
	QWidget dialog;
	/* Qt's SNI ProvideXdgActivationToken writes the environment identically
	 * for Activate and a D-Bus menu Show action. */
	qputenv("XDG_ACTIVATION_TOKEN", token.toUtf8());
	StorePlatformActivationToken({});
	assert_true(qgetenv("XDG_ACTIVATION_TOKEN").isEmpty());
	dialog.show();
	assert_true(QTest::qWaitForWindowExposed(dialog.windowHandle()));
	assert_true(ActivatePlatformWindow(&main, {}));
	assert_true(QTest::qWaitForWindowActive(main.windowHandle()));
	assert_true(qgetenv("XDG_ACTIVATION_TOKEN").isEmpty());
}

inline int run()
{
	const CMUnitTest tests[] = {cmocka_unit_test(reserved_token_activates_main_after_dialog)};
	return cmocka_run_group_tests_name("wayland_activation", tests, nullptr, nullptr);
}
} // namespace wayland_activation_tests
