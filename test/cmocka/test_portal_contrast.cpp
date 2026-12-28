#include <QCoreApplication>
#include <QDBusVariant>
#include <QDBusVirtualObject>
#include <QElapsedTimer>
#include <QProcess>
#include <QStandardPaths>
#include <QTemporaryFile>
#include <QThread>

#include "portal-contrast.hpp"

#include <atomic>
#include <setjmp.h>
#include <stdarg.h>
#include <stddef.h>
#include <cstdint>
#include <cstdio>

/* After Qt: its macros have the names of Qt functions. */
extern "C" {
#include <cmocka.h>
}

/* obs-rust/obs-studio#7791: OBS asks the desktop portal for high contrast when
 * it applies a theme, so also while it starts, on the UI thread. With a portal
 * that owned its name but did not answer, each check took 25 s, or 50 s when
 * only the second call got no answer.
 *
 * The real query against a fake portal in a thread of its own, on a private
 * bus. Needs dbus-daemon, and exits with SKIP_EXIT without it. */

#define SKIP_EXIT 77
#define LIMIT_MS 500
/* Far more than the limit, and far less than the 25 s of D-Bus. */
#define BOUNDED_MS 10000

static QString bus_address;

struct Behaviour {
	bool answers_version = true;
	bool answers_contrast = true;
	unsigned version = 2;
	unsigned contrast = 1;
	unsigned version_delay_ms = 0;
};

/* It gets every call on the portal's path. A call it does not answer stays
 * without a reply, as with a portal that hangs. */
class FakePortal : public QDBusVirtualObject {
public:
	explicit FakePortal(const Behaviour &behaviour) : behaviour(behaviour) {}

	QString introspect(const QString &) const override { return {}; }

	bool handleMessage(const QDBusMessage &message, const QDBusConnection &connection) override
	{
		const bool version = message.member() == "Get";
		(version ? version_calls : contrast_calls)++;
		if (version) {
			QThread::msleep(behaviour.version_delay_ms);
		}
		if (version ? behaviour.answers_version : behaviour.answers_contrast) {
			const unsigned value = version ? behaviour.version : behaviour.contrast;
			connection.send(message.createReply(QVariant::fromValue(QDBusVariant(value))));
		}
		return true;
	}

	const Behaviour behaviour;
	std::atomic<int> version_calls = 0;
	std::atomic<int> contrast_calls = 0;
};

struct Outcome {
	PortalContrast contrast;
	qint64 elapsed_ms = 0;
	int version_calls = 0;
	int contrast_calls = 0;
};

static Outcome ask(int limit_ms)
{
	Outcome outcome;
	QElapsedTimer timer;
	timer.start();
	outcome.contrast = QueryPortalContrast(QDBusConnection::connectToBus(bus_address, "obs"), limit_ms);
	outcome.elapsed_ms = timer.elapsed();
	fprintf(stderr, "%lld ms, high contrast %d, \"%s\"\n", (long long)outcome.elapsed_ms, outcome.contrast.enabled,
		outcome.contrast.problem.toUtf8().constData());
	return outcome;
}

/* The portal is gone when this returns: a failed cmocka assertion jumps over
 * destructors, so the cases check only the outcome. */
static Outcome ask_portal(const Behaviour &behaviour, int limit_ms)
{
	Outcome outcome;
	QThread thread;
	FakePortal portal(behaviour);
	portal.moveToThread(&thread);
	thread.start();

	QDBusConnection bus = QDBusConnection::connectToBus(bus_address, "portal");
	const bool ready = bus.registerVirtualObject("/org/freedesktop/portal/desktop", &portal) &&
			   bus.registerService("org.freedesktop.portal.Desktop");
	if (ready) {
		outcome = ask(limit_ms);
		bus.unregisterService("org.freedesktop.portal.Desktop");
	}
	bus.unregisterObject("/org/freedesktop/portal/desktop");
	QDBusConnection::disconnectFromBus("portal");
	thread.quit();
	thread.wait();

	outcome.version_calls = portal.version_calls;
	outcome.contrast_calls = portal.contrast_calls;
	assert_true(ready);
	return outcome;
}

static void a_silent_portal_is_bounded(void **)
{
	Behaviour behaviour;
	behaviour.answers_version = false;

	const Outcome outcome = ask_portal(behaviour, LIMIT_MS);
	assert_false(outcome.contrast.enabled);
	assert_true(outcome.elapsed_ms < BOUNDED_MS);
	assert_true(outcome.contrast.problem.contains("Get "));
	assert_true(outcome.contrast.problem.contains("500 ms"));
	assert_int_equal(outcome.contrast_calls, 0);
}

static void a_portal_that_stops_after_the_version_is_bounded(void **)
{
	Behaviour behaviour;
	behaviour.answers_contrast = false;

	const Outcome outcome = ask_portal(behaviour, LIMIT_MS);
	assert_false(outcome.contrast.enabled);
	assert_true(outcome.elapsed_ms < BOUNDED_MS);
	assert_true(outcome.contrast.problem.contains("ReadOne "));
	assert_true(outcome.contrast.problem.contains("500 ms"));
}

/* The second call gets what the first one left, not a new limit: 6 s in all,
 * where two limits would take 9 s. */
static void both_calls_share_one_limit(void **)
{
	Behaviour behaviour;
	behaviour.answers_contrast = false;
	behaviour.version_delay_ms = 3000;

	const Outcome outcome = ask_portal(behaviour, 6000);
	assert_false(outcome.contrast.enabled);
	assert_int_equal(outcome.contrast_calls, 1);
	assert_true(outcome.elapsed_ms >= 3000);
	assert_true(outcome.elapsed_ms < 8500);
}

/* Guard: a portal that answers decides. */
static void an_answer_decides(void **)
{
	for (unsigned value : {0u, 1u}) {
		Behaviour behaviour;
		behaviour.contrast = value;

		const Outcome outcome = ask_portal(behaviour, BOUNDED_MS);
		assert_int_equal(outcome.contrast.enabled, value);
		assert_true(outcome.contrast.problem.isEmpty());
		assert_int_equal(outcome.version_calls, 1);
		assert_int_equal(outcome.contrast_calls, 1);
	}
}

/* The log said "version 1" for every old portal. */
static void an_old_portal_is_named_by_its_version(void **)
{
	Behaviour behaviour;
	behaviour.version = 0;

	const Outcome outcome = ask_portal(behaviour, BOUNDED_MS);
	assert_false(outcome.contrast.enabled);
	assert_true(outcome.contrast.problem.contains("version 0 "));
	assert_int_equal(outcome.contrast_calls, 0);
}

/* Guard: without a portal the bus says so at once. */
static void no_portal(void **)
{
	const Outcome outcome = ask(BOUNDED_MS);
	assert_false(outcome.contrast.enabled);
	assert_false(outcome.contrast.problem.isEmpty());
	assert_true(outcome.elapsed_ms < BOUNDED_MS);
}

int main(int argc, char **argv)
{
	QCoreApplication app(argc, argv);
	const QString daemon = QStandardPaths::findExecutable("dbus-daemon");
	if (daemon.isEmpty()) {
		fprintf(stderr, "skipped: needs dbus-daemon\n");
		return SKIP_EXIT;
	}

	/* No service folders: the bus must not start the desktop's own portal. */
	QTemporaryFile config;
	if (!config.open()) {
		fprintf(stderr, "no temporary file\n");
		return 1;
	}
	config.write(
		"<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen>"
		"<policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/><allow own=\"*\"/></policy>"
		"</busconfig>");
	config.close();

	QProcess bus;
	bus.start(daemon, {"--config-file=" + config.fileName(), "--nofork", "--print-address"});
	if (!bus.waitForStarted() || !bus.waitForReadyRead()) {
		fprintf(stderr, "dbus-daemon did not start\n");
		return 1;
	}
	bus_address = QString::fromUtf8(bus.readLine()).trimmed();

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(a_silent_portal_is_bounded),
		cmocka_unit_test(a_portal_that_stops_after_the_version_is_bounded),
		cmocka_unit_test(both_calls_share_one_limit),
		cmocka_unit_test(an_answer_decides),
		cmocka_unit_test(an_old_portal_is_named_by_its_version),
		cmocka_unit_test(no_portal),
	};
	const int failed = cmocka_run_group_tests(tests, nullptr, nullptr);

	QDBusConnection::disconnectFromBus("obs");
	bus.terminate();
	bus.waitForFinished();
	return failed;
}
