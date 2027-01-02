/* The Add Source dialog's source buttons show the whole source name
 * (obs-rust/obs-studio#8209, upstream obsproject/obs-studio#14391).
 *
 * A SourceSelectButton is 160 px wide and its name label is cut to that width,
 * so "[Scene Component] Face Cam Foreground" and "[Scene Component] Face Cam
 * Background" read the same, and their thumbnails can be the same too. The
 * button's tooltip carries the whole name, and the tooltip and the accessible
 * name follow a rename.
 *
 * Builds the real button (frontend/components/SourceSelectButton.cpp.hpp) on
 * Qt's offscreen platform. The source is a fake pointer: the libobs calls the
 * button makes on it are wrapped (--wrap) and its signal handler is a real
 * one, so no obs_startup() is needed. The thumbnails are stand-ins
 * (test/cmocka/source-select-button-stubs). */

#include "frontend/components/SourceSelectButton.cpp.hpp"

#include <QAbstractButton>
#include <QApplication>
#include <QLabel>

#include <cstdio>

static int fake_source_storage;
static int fake_weak_storage;
static obs_source_t *const fake_source = reinterpret_cast<obs_source_t *>(&fake_source_storage);
static obs_weak_source_t *const fake_weak = reinterpret_cast<obs_weak_source_t *>(&fake_weak_storage);
static signal_handler_t *handler;
static const char *source_name = "";

extern "C" {
const char *__real_obs_source_get_name(const obs_source_t *source);
const char *__real_obs_source_get_uuid(const obs_source_t *source);
signal_handler_t *__real_obs_source_get_signal_handler(const obs_source_t *source);
obs_source_t *__real_obs_weak_source_get_source(obs_weak_source_t *weak);
void __real_obs_weak_source_addref(obs_weak_source_t *weak);
void __real_obs_weak_source_release(obs_weak_source_t *weak);
void __real_obs_source_release(obs_source_t *source);

EXPORT const char *__wrap_obs_source_get_name(const obs_source_t *source);
EXPORT const char *__wrap_obs_source_get_uuid(const obs_source_t *source);
EXPORT signal_handler_t *__wrap_obs_source_get_signal_handler(const obs_source_t *source);
EXPORT obs_source_t *__wrap_obs_weak_source_get_source(obs_weak_source_t *weak);
EXPORT void __wrap_obs_weak_source_addref(obs_weak_source_t *weak);
EXPORT void __wrap_obs_weak_source_release(obs_weak_source_t *weak);
EXPORT void __wrap_obs_source_release(obs_source_t *source);

const char *__wrap_obs_source_get_name(const obs_source_t *source)
{
	return source == fake_source ? source_name : __real_obs_source_get_name(source);
}

const char *__wrap_obs_source_get_uuid(const obs_source_t *source)
{
	return source == fake_source ? "00000000-0000-4000-8000-000000000001" : __real_obs_source_get_uuid(source);
}

signal_handler_t *__wrap_obs_source_get_signal_handler(const obs_source_t *source)
{
	return source == fake_source ? handler : __real_obs_source_get_signal_handler(source);
}

obs_source_t *__wrap_obs_weak_source_get_source(obs_weak_source_t *weak)
{
	return weak == fake_weak ? fake_source : __real_obs_weak_source_get_source(weak);
}

void __wrap_obs_weak_source_addref(obs_weak_source_t *weak)
{
	if (weak != fake_weak) {
		__real_obs_weak_source_addref(weak);
	}
}

void __wrap_obs_weak_source_release(obs_weak_source_t *weak)
{
	if (weak != fake_weak) {
		__real_obs_weak_source_release(weak);
	}
}

void __wrap_obs_source_release(obs_source_t *source)
{
	if (source != fake_source) {
		__real_obs_source_release(source);
	}
}
}

static int failures;

static void expect_text(const char *what, const QString &got, const char *want)
{
	if (got != QString::fromUtf8(want)) {
		std::fprintf(stderr, "FAIL: %s is \"%s\", expected \"%s\"\n", what, got.toUtf8().constData(), want);
		failures++;
	} else {
		std::fprintf(stderr, "ok: %s is \"%s\"\n", what, want);
	}
}

static void settle()
{
	for (int i = 0; i < 5; i++) {
		QApplication::sendPostedEvents();
		QApplication::processEvents();
	}
}

static void rename_source(const char *prev, const char *next)
{
	calldata_t cd = {};
	calldata_set_ptr(&cd, "source", fake_source);
	calldata_set_string(&cd, "new_name", next);
	calldata_set_string(&cd, "prev_name", prev);
	source_name = next;
	signal_handler_signal(handler, "rename", &cd);
	calldata_free(&cd);
	settle();
}

static const char long_name[] = "[Scene Component] Face Cam Foreground";
static const char new_name[] = "[Scene Component] Face Cam Background";

/* The button is far narrower than the name, so its label is cut; the
 * tooltip has the whole name. */
static void tooltip_has_the_whole_name()
{
	source_name = long_name;
	SourceSelectButton button{OBSWeakSource(fake_weak)};
	button.resize(160, 120);
	button.show();
	settle();

	QLabel *label = button.findChild<QLabel *>("name");
	if (!label) {
		std::fprintf(stderr, "FAIL: the button has no name label\n");
		failures++;
		return;
	}
	if (label->width() >= label->fontMetrics().horizontalAdvance(QString::fromUtf8(long_name))) {
		std::fprintf(stderr, "FAIL: setup: the label is %d px wide, the name fits\n", label->width());
		failures++;
	}

	expect_text("tooltip", button.toolTip(), long_name);
	expect_text("accessible name", button.accessibleName(), long_name);
}

/* A rename updates the label, the tooltip and the accessible name. */
static void rename_updates_tooltip_and_accessible_name()
{
	source_name = long_name;
	SourceSelectButton button{OBSWeakSource(fake_weak)};
	button.show();
	settle();

	rename_source(long_name, new_name);

	QLabel *label = button.findChild<QLabel *>("name");
	expect_text("label after rename", label ? label->text() : QString(), new_name);
	expect_text("tooltip after rename", button.toolTip(), new_name);
	expect_text("accessible name after rename", button.accessibleName(), new_name);
}

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	handler = signal_handler_create();
	signal_handler_add(handler, "void destroy(ptr source)");
	signal_handler_add(handler, "void rename(ptr source, string new_name, string prev_name)");

	tooltip_has_the_whole_name();
	rename_updates_tooltip_and_accessible_name();

	signal_handler_destroy(handler);

	if (failures) {
		std::fprintf(stderr, "%d check(s) failed\n", failures);
		return 1;
	}
	std::fprintf(stderr, "all checks passed\n");
	return 0;
}
