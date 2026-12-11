/* VST 2.x filter: the editor window title names the source and the filter
 * ("Source: Filter - Effect") from the moment it opens, and follows renames
 * (obs-rust/obs-studio#6570). obs-vst used to copy both names into
 * std::strings on every audio packet, so before any audio had flowed the
 * editor came up titled "VST 2.x - Effect", and a rename showed only after
 * the next packet. The names are now read when the editor opens, off the
 * audio thread.
 *
 * Reuses the obs-vst test module and plug-in built for
 * test_vst_editor_close. Qt's offscreen platform; obs_startup needs a
 * display, so it runs under xvfb-run and skips without one. */

#include <QApplication>
#include <QElapsedTimer>
#include <QWidget>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

#include <obs.h>

#define PARENT_ID "test_vst_title_parent"
#define EFFECT "Editor Close Test"

static bool obs_up;

static void pump(int ms = 200)
{
	QElapsedTimer t;
	t.start();
	while (t.elapsed() < ms) {
		QCoreApplication::processEvents(QEventLoop::AllEvents, 20);
		QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
	}
}

static QString editor_title()
{
	for (QWidget *w : QApplication::topLevelWidgets()) {
		if (w->isVisible() && w->windowTitle().contains(EFFECT)) {
			return w->windowTitle();
		}
	}
	return QString();
}

static void click(obs_source_t *filter, const char *name)
{
	obs_properties_t *props = obs_source_properties(filter);
	obs_property_t *p = obs_properties_get(props, name);
	assert_non_null(p);
	obs_property_button_clicked(p, filter);
	obs_properties_destroy(props);
}

static const char *parent_name(void *)
{
	return "VST title parent";
}

static void *parent_create(obs_data_t *, obs_source_t *)
{
	return bzalloc(1);
}

static void parent_destroy(void *data)
{
	bfree(data);
}

static void title_names_source_and_filter_without_audio(void **)
{
	if (!obs_up) {
		skip();
	}

	obs_source_t *parent = obs_source_create_private(PARENT_ID, "Mic", nullptr);
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "plugin_path", VST_TEST_PLUGIN_PATH);
	obs_source_t *filter = obs_source_create_private("vst_filter", "Reverb", settings);
	obs_data_release(settings);
	assert_non_null(filter);
	obs_source_filter_add(parent, filter);

	/* No audio has reached the filter. */
	click(filter, "open_vst_settings");
	pump();
	assert_string_equal(editor_title().toUtf8().constData(), "Mic: Reverb - " EFFECT);
	click(filter, "close_vst_settings");
	pump();

	obs_source_set_name(parent, "Desk Mic");
	obs_source_set_name(filter, "Hall");
	click(filter, "open_vst_settings");
	pump();
	assert_string_equal(editor_title().toUtf8().constData(), "Desk Mic: Hall - " EFFECT);
	click(filter, "close_vst_settings");
	pump();

	obs_source_filter_remove(parent, filter);
	obs_source_release(filter);
	obs_source_release(parent);
	obs_wait_for_destroy_queue();
	pump();
}

static void quiet_log(int, const char *, va_list, void *) {}

static int setup(void **)
{
	base_set_log_handler(quiet_log, nullptr);
	obs_up = obs_startup("en-US", nullptr, nullptr);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}

	obs_audio_info oai = {};
	oai.samples_per_sec = 48000;
	oai.speakers = SPEAKERS_STEREO;
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "skipped: obs_reset_audio failed\n");
		obs_up = false;
		return 0;
	}

	obs_source_info parent = {};
	parent.id = PARENT_ID;
	parent.type = OBS_SOURCE_TYPE_INPUT;
	parent.output_flags = OBS_SOURCE_AUDIO;
	parent.get_name = parent_name;
	parent.create = parent_create;
	parent.destroy = parent_destroy;
	obs_register_source(&parent);

	obs_module_t *module = nullptr;
	if (obs_open_module(&module, VST_MODULE_PATH, VST_DATA_PATH) != MODULE_SUCCESS || !obs_init_module(module)) {
		fprintf(stderr, "could not load obs-vst\n");
		return -1;
	}
	return 0;
}

static int teardown(void **)
{
	if (obs_up) {
		pump();
		obs_shutdown();
	}
	return 0;
}

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(title_names_source_and_filter_without_audio),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
