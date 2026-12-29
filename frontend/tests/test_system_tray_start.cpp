/* The tray icon must not keep OBS from starting (obs-rust/obs-studio#3241):
 * showing it asks the desktop, and macOS once never answered. So OBSInit only
 * prepares the tray, and the event loop shows it.
 *
 * The real OBSBasic_SysTray.cpp.hpp, with a tray that records. */
#include "frontend/build/frontend-widgets.pch.hpp"

#include <QApplication>
#include <QFile>

#include <cstdio>
#include <memory>

bool opt_minimize_tray = false;

static int failures;

static void check(bool ok, const char *what)
{
	if (!ok) {
		std::fprintf(stderr, "FAILED: %s\n", what);
		failures++;
	}
}

static std::unique_ptr<OBSBasic> start(bool enabled = true, bool whenStarted = false)
{
	RecordingTray::created = RecordingTray::shown = RecordingTray::hidden = 0;
	RecordingTray::available = true;
	fakeApp = {};
	fakeApp.config = {enabled, whenStarted};
	dockIconVisible = true;

	/* As in OBSBasic::OBSInit() */
	auto window = std::make_unique<OBSBasic>();
	window->SystemTray(true);
	window->ShowSystemTrayLater();
	return window;
}

static void event_loop()
{
	QCoreApplication::processEvents();
	QCoreApplication::processEvents();
}

static void shown_once_by_the_event_loop()
{
	auto window = start();
	check(RecordingTray::shown == 0, "startup does not show the tray");
	check(window->trayIcon && window->trayMenu && window->showHide,
	      "the tray and its menu exist for plugins that ask during startup");
	event_loop();
	check(RecordingTray::created == 1 && RecordingTray::shown == 1, "the event loop shows one tray, once");
	check(window->trayIcon->isVisible(), "the tray stays");
}

static void a_disabled_tray_is_never_shown()
{
	auto window = start(false);
	event_loop();
	check(RecordingTray::shown == 0, "a disabled tray does not appear, not even for a moment");
	fakeApp.config.enabled = true;
	window->SystemTray(false);
	check(RecordingTray::shown == 1, "turning it on in the settings shows it");
	fakeApp.config.enabled = false;
	window->SystemTray(false);
	check(RecordingTray::hidden == 1, "turning it off hides it");
}

static void starting_in_the_tray_hides_at_once()
{
	opt_minimize_tray = true;
	auto window = start();
	check(!window->previewShown && !dockIconVisible, "started in the tray: the preview is off at once");
	check(!opt_minimize_tray, "the option counts for one start");
	event_loop();
	check(RecordingTray::shown == 1, "started in the tray: the tray appears");

	auto other = start(true, true);
	check(!other->previewShown, "the setting does the same");
}

static void nothing_after_the_end()
{
	auto window = start();
	window.reset();
	event_loop();
	check(RecordingTray::shown == 0, "no tray for a window that is gone");

	window = start();
	window->closing = true;
	event_loop();
	check(RecordingTray::shown == 0, "no tray for a window that closes");

	window = start();
	fakeApp.quitting = true;
	event_loop();
	check(RecordingTray::shown == 0, "no tray when OBS quits");
}

static void a_stream_started_meanwhile_shows_in_the_icon()
{
	auto window = start();
	window->active = true;
	event_loop();
	check(window->activeIcons == 1, "the icon is the active one");
	check(window->activations == 0, "the activation is not counted twice");
}

static void without_a_tray_nothing_happens()
{
	RecordingTray::available = false;
	RecordingTray::created = 0;
	OBSBasic window;
	window.SystemTray(true);
	window.ShowSystemTrayLater();
	event_loop();
	check(RecordingTray::created == 0 && !window.trayIcon, "a desktop without a tray gets none");
}

/* OBSInit cannot be built here. It must queue the tray as its last step: an
 * earlier one could run in the event loop of a dialog during startup. */
static void startup_queues_the_tray_last()
{
	QFile file(QStringLiteral(OBS_BASIC_SOURCE));
	check(file.open(QIODevice::ReadOnly), "OBSBasic.cpp.hpp can be read");
	const QByteArray source = file.readAll();
	const auto begin = source.indexOf("void OBSBasic::OBSInit()");
	const auto end = source.indexOf("\n}\n", begin);
	const auto summary = source.indexOf("OBSBasic::OBSInit: %.0f ms", begin);
	const auto tray = source.indexOf("ShowSystemTrayLater();", begin);
	check(begin >= 0 && summary > begin && tray > summary && tray < end,
	      "OBSInit queues the tray after everything else");
}

int main(int argc, char *argv[])
{
	QApplication app(argc, argv);
	QApplication::setQuitOnLastWindowClosed(false);
	shown_once_by_the_event_loop();
	a_disabled_tray_is_never_shown();
	starting_in_the_tray_hides_at_once();
	nothing_after_the_end();
	a_stream_started_meanwhile_shows_in_the_icon();
	without_a_tray_nothing_happens();
	startup_queues_the_tray_last();
	if (!failures) {
		std::puts("all passed");
	}
	return failures ? 1 : 0;
}
