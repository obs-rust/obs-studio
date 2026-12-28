/* Plugin Manager (frontend/plugin-manager) with third-party plugins that are
 * not loaded.
 *
 * Safe Mode and --only-bundled-plugins load only the bundled modules
 * (PluginManager::Mode::CoreOnly). That is not a failure, so OBS must not
 * show the "plugins failed to load" dialog, and the cached third-party
 * plugins are not "Missing": their rows must not offer the trash button that
 * deletes their saved settings (obsproject/obs-studio#13948).
 *
 * Removing a Missing entry with its trash button must remove that entry and
 * leave every other row acting on its own plugin: the next trash button
 * removes its own entry, and a toggle changes its own plugin
 * (obsproject/obs-studio#14005). Turning a plugin off still asks for a
 * restart.
 *
 * The real PluginManager, PluginManagerWindow and InstalledPluginRow are built
 * against stand-ins for the frontend app (plugin-manager-stubs/) and for the
 * libobs module calls (below), and run on Qt's offscreen platform: no display,
 * no libobs core. Buttons are clicked the way a user clicks them. */

#include <OBSApp.hpp>
#include <qt-wrappers.hpp>
#include <widgets/OBSBasic.hpp>

#include <plugin-manager/InstalledPluginRow.hpp>
#include <plugin-manager/PluginManager.hpp>
#include <plugin-manager/PluginModuleLoader.hpp>
#include <plugin-manager/PluginManagerWindow.hpp>

#include <components/InfoChip.hpp>

#include <Idian/InlineButton.hpp>
#include <Idian/ListHeader.hpp>
#include <Idian/RowList.hpp>
#include <Idian/ToggleSwitch.hpp>

#include <QApplication>
#include <QLabel>
#include <QTemporaryDir>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <functional>
#include <string>
#include <thread>
#include <vector>

/* ---- frontend stand-ins ------------------------------------------------- */

bool safe_mode = false;
bool disable_3p_plugins = false;
bool restart = false;

static OBSApp app_stub;

OBSApp *App()
{
	return &app_stub;
}

OBSBasic *OBSBasic::Get()
{
	return nullptr;
}

QMessageBox::StandardButton OBSMessageBox::question(QWidget *, const QString &, const QString &,
						    QMessageBox::StandardButtons, QMessageBox::StandardButton)
{
	return QMessageBox::No;
}

extern "C" bool obs_frontend_is_safe_mode_enabled(void)
{
	return safe_mode;
}

/* ---- libobs module calls ------------------------------------------------ */

/* A module the fake libobs knows: loaded (obs_get_module), or not loaded on
 * purpose (obs_get_disabled_module). Anything else does not exist. */
struct FakeModule {
	std::string name;
	bool loaded;
	std::string file_name;
};

static std::deque<FakeModule> fake_modules;

static FakeModule *find_fake(const char *name, bool loaded)
{
	for (FakeModule &m : fake_modules) {
		if (m.name == name && m.loaded == loaded) {
			return &m;
		}
	}
	return nullptr;
}

static obs_module_t *as_module(FakeModule *m)
{
	return reinterpret_cast<obs_module_t *>(m);
}

static FakeModule *as_fake(obs_module_t *m)
{
	return reinterpret_cast<FakeModule *>(m);
}

static log_handler_t active_log_handler;
static void *active_log_param;
static std::vector<std::string> fake_loader_log_lines;
static std::vector<std::string> fake_loader_failures;
static std::function<void()> fake_loader_action;

extern "C" {
void base_get_log_handler(log_handler_t *handler, void **param)
{
	if (handler) {
		*handler = active_log_handler;
	}
	if (param) {
		*param = active_log_param;
	}
}

void base_set_log_handler(log_handler_t handler, void *param)
{
	active_log_handler = handler;
	active_log_param = param;
}

void blog(int level, const char *format, ...)
{
	va_list args;
	va_start(args, format);
	if (active_log_handler) {
		active_log_handler(level, format, args, active_log_param);
	} else {
		vfprintf(stderr, format, args);
		fputc('\n', stderr);
	}
	va_end(args);
}

void obs_load_plugins(obs_runtime_module_info *, obs_module_failure_info *error)
{
	if (fake_loader_action) {
		fake_loader_action();
	} else {
		for (const std::string &line : fake_loader_log_lines) {
			blog(LOG_WARNING, "%s", line.c_str());
		}
	}

	error->count = fake_loader_failures.size();
	size_t table_size = (error->count + 1) * sizeof(char *);
	size_t total_size = table_size;
	for (const std::string &name : fake_loader_failures) {
		total_size += name.size() + 1;
	}
	char *allocation = static_cast<char *>(calloc(total_size, 1));
	error->failed_modules = reinterpret_cast<char **>(allocation);
	char *offset = allocation + table_size;
	for (size_t i = 0; i < error->count; ++i) {
		const std::string &name = fake_loader_failures[i];
		error->failed_modules[i] = offset;
		memcpy(offset, name.c_str(), name.size() + 1);
		offset += name.size() + 1;
	}
}

void obs_module_failure_info_free(obs_module_failure_info *info)
{
	free(info->failed_modules);
	info->failed_modules = nullptr;
}

obs_module_t *obs_get_module(const char *name)
{
	return as_module(find_fake(name, true));
}

obs_module_t *obs_get_disabled_module(const char *name)
{
	return as_module(find_fake(name, false));
}

bool obs_is_legacy_module(obs_module_t *)
{
	return false;
}

bool obs_is_core_module(obs_module_t *)
{
	return false;
}

const char *obs_get_module_file_name(obs_module_t *module)
{
	FakeModule *m = as_fake(module);
	m->file_name = m->name + ".so";
	return m->file_name.c_str();
}

const char *obs_get_module_name(obs_module_t *)
{
	return nullptr;
}

const char *obs_get_module_id(obs_module_t *)
{
	return nullptr;
}

const char *obs_get_module_version(obs_module_t *)
{
	return nullptr;
}

bool obs_load_core_modules(void)
{
	return true;
}

void obs_log_loaded_modules(void) {}

void obs_post_load_modules(void) {}

void obs_enum_modules(obs_enum_module_callback_t callback, void *param)
{
	for (FakeModule &m : fake_modules) {
		if (m.loaded) {
			callback(param, as_module(&m));
		}
	}
}

void obs_add_disabled_module(const char *) {}

void obs_module_add_source(obs_module_t *, const char *) {}
void obs_module_add_output(obs_module_t *, const char *) {}
void obs_module_add_encoder(obs_module_t *, const char *) {}
void obs_module_add_service(obs_module_t *, const char *) {}

bool obs_enum_source_types(size_t, const char **)
{
	return false;
}

bool obs_enum_output_types(size_t, const char **)
{
	return false;
}

bool obs_enum_encoder_types(size_t, const char **)
{
	return false;
}

bool obs_enum_service_types(size_t, const char **)
{
	return false;
}

obs_module_t *obs_source_get_module(const char *)
{
	return nullptr;
}

obs_module_t *obs_output_get_module(const char *)
{
	return nullptr;
}

obs_module_t *obs_encoder_get_module(const char *)
{
	return nullptr;
}

obs_module_t *obs_service_get_module(const char *)
{
	return nullptr;
}
}

/* The platform loaders (PluginModuleLoader_*.cpp) are not built here: a full
 * load reports what the test sets. */
static OBS::PluginManager::State plugin_load_result;
static int plugin_load_calls;

namespace OBS {
PluginManager::State PluginManager::loadPlugins(bool)
{
	plugin_load_calls++;
	return plugin_load_result;
}

PluginManager::State PluginManager::loadLegacyPlugins(bool)
{
	return State::Success;
}
} // namespace OBS

/* ---- helpers ------------------------------------------------------------ */

using OBS::ModuleInfo;
using OBS::PluginManager;
using OBS::PluginManagerWindow;

static ModuleInfo cached(const char *name, bool enabled = true)
{
	ModuleInfo m{};
	m.module_name = name;
	m.enabled = enabled;
	m.enabledAtLaunch = enabled;
	return m;
}

static void add_fake(const char *name, bool loaded)
{
	fake_modules.push_back({name, loaded, {}});
}

/* One row of the window as the user sees it. */
struct Row {
	OBS::InstalledPluginRow *widget = nullptr;
	QString name;
	QString section; /* the ListHeader title key of its list */
	QStringList chips;
	idian::ToggleSwitch *toggle = nullptr;
	idian::InlineButton *trash = nullptr;
};

static QString section_of(QWidget *row)
{
	QWidget *w = row->parentWidget();
	while (w && !qobject_cast<idian::RowList *>(w)) {
		w = w->parentWidget();
	}
	if (!w) {
		return {};
	}
	for (idian::ListHeader *header : w->findChildren<idian::ListHeader *>()) {
		for (QLabel *label : header->findChildren<QLabel *>()) {
			if (label->text().startsWith("PluginManager.Section.") && label->text().endsWith(".Title")) {
				return label->text();
			}
		}
	}
	return {};
}

static std::vector<Row> rows_of(PluginManagerWindow &window)
{
	std::vector<Row> rows;
	for (OBS::InstalledPluginRow *widget : window.findChildren<OBS::InstalledPluginRow *>()) {
		Row row;
		row.widget = widget;
		row.section = section_of(widget);
		for (QLabel *label : widget->findChildren<QLabel *>()) {
			if (qobject_cast<InfoChip *>(label)) {
				row.chips << label->text();
			} else if (row.name.isEmpty() && label->property("class").toString().contains("title")) {
				row.name = label->text();
			}
		}
		row.toggle = widget->findChild<idian::ToggleSwitch *>();
		row.trash = widget->findChild<idian::InlineButton *>();
		rows.push_back(row);
	}
	return rows;
}

static Row row_named(PluginManagerWindow &window, const char *name)
{
	for (const Row &row : rows_of(window)) {
		if (row.name == name) {
			return row;
		}
	}
	fail_msg("no row for '%s' in the Plugin Manager", name);
	return {};
}

static bool has_label(QWidget &window, const char *text)
{
	for (QLabel *label : window.findChildren<QLabel *>()) {
		if (label->text() == text) {
			return true;
		}
	}
	return false;
}

static bool has_label_containing(QWidget &window, const QString &text)
{
	for (QLabel *label : window.findChildren<QLabel *>()) {
		if (label->text().contains(text)) {
			return true;
		}
	}
	return false;
}

static std::string names(const std::vector<ModuleInfo> &modules)
{
	std::string out;
	for (const ModuleInfo &m : modules) {
		out += (out.empty() ? "" : ", ") + m.module_name + (m.enabled ? "" : " (off)");
	}
	return out;
}

static const ModuleInfo *module_named(const std::vector<ModuleInfo> &modules, const char *name)
{
	for (const ModuleInfo &m : modules) {
		if (m.module_name == name) {
			return &m;
		}
	}
	return nullptr;
}

/* Rows of plugins that are cached but were skipped at launch (Safe Mode or
 * --only-bundled-plugins): listed as installed and disabled, never as
 * Missing, and without a trash button. */
static void assert_skipped_rows(PluginManagerWindow &window, const char *mode)
{
	for (const char *name : {"plugin-on", "plugin-off"}) {
		Row row = row_named(window, name);
		if (row.chips.contains("PluginManager.Status.Missing") || row.trash) {
			fail_msg(
				"%s: '%s' is listed as Missing (chips '%s', trash button %s); it was not loaded on purpose",
				mode, name, row.chips.join(",").toUtf8().constData(), row.trash ? "shown" : "hidden");
		}
		if (row.section != "PluginManager.Section.Manage.Title") {
			fail_msg("%s: '%s' is in section '%s', expected the Installed section", mode, name,
				 row.section.toUtf8().constData());
		}
		if (!row.chips.contains("PluginManager.Status.Disabled")) {
			fail_msg("%s: '%s' has chips '%s', expected 'Disabled'", mode, name,
				 row.chips.join(",").toUtf8().constData());
		}
	}
}

/* cmocka leaves a failed test with longjmp, past C++ destructors: the window
 * under test lives here and teardown deletes it. */
static PluginManagerWindow *window_under_test;

static PluginManagerWindow &open_window(const std::vector<ModuleInfo> &modules)
{
	window_under_test = new PluginManagerWindow(modules, {});
	return *window_under_test;
}

static PluginManagerWindow &open_window_with_failures(const std::vector<ModuleInfo> &modules,
						      const OBS::ModuleFailureList &failures)
{
	window_under_test = new PluginManagerWindow(modules, failures);
	return *window_under_test;
}

static int teardown(void **)
{
	delete window_under_test;
	window_under_test = nullptr;
	return 0;
}

static int setup(void **)
{
	safe_mode = false;
	disable_3p_plugins = false;
	restart = false;
	fake_modules.clear();
	fake_loader_log_lines.clear();
	fake_loader_failures.clear();
	fake_loader_action = nullptr;
	base_set_log_handler(nullptr, nullptr);
	(void)moduleLoadLogCaptureFinish();
	plugin_load_result = PluginManager::State::Success;
	plugin_load_calls = 0;
	return 0;
}

/* ---- #13948: Safe Mode and --only-bundled-plugins ----------------------- */

static PluginManager::State load_state_for(PluginManager::Mode mode)
{
	QTemporaryDir config;
	assert_true(config.isValid());
	app_stub.userPluginManagerSettingsLocation = config.path().toStdString();
	std::filesystem::create_directories(app_stub.userPluginManagerSettingsLocation / OBS_CONFIG_DIRECTORY /
					    "plugin_manager");

	PluginManager manager;
	manager.setPluginMode(mode);
	manager.loadAllPlugins(false);
	return manager.loadState();
}

static const char *state_name(PluginManager::State state)
{
	switch (state) {
	case PluginManager::State::Success:
		return "Success";
	case PluginManager::State::PartialFailure:
		return "PartialFailure";
	case PluginManager::State::Failure:
		return "Failure";
	}
	return "?";
}

/* Safe Mode and --only-bundled-plugins: the bundled modules loaded and no
 * third-party plugin was meant to load, so nothing failed. Any other state
 * puts up the "plugins failed to load" dialog after the main window opens. */
static void core_only_load_reports_success(void **)
{
	PluginManager::State state = load_state_for(PluginManager::Mode::CoreOnly);
	if (state != PluginManager::State::Success) {
		fail_msg("a core-only load (Safe Mode, --only-bundled-plugins) left the load state at %s; "
			 "OBS shows the plugin failure dialog for anything but Success",
			 state_name(state));
	}
	assert_int_equal(plugin_load_calls, 0);
}

/* Guard: a normal start still reports what the third-party load did. */
static void full_load_reports_plugin_failures(void **)
{
	plugin_load_result = PluginManager::State::PartialFailure;
	assert_int_equal(load_state_for(PluginManager::Mode::Full), PluginManager::State::PartialFailure);
	assert_int_equal(plugin_load_calls, 1);

	plugin_load_result = PluginManager::State::Success;
	assert_int_equal(load_state_for(PluginManager::Mode::Full), PluginManager::State::Success);
}

static void safe_mode_lists_skipped_plugins_as_installed(void **)
{
	safe_mode = true;
	/* Cached from an earlier normal start, not loaded now. */
	PluginManagerWindow &window = open_window({cached("plugin-on"), cached("plugin-off", false)});
	assert_skipped_rows(window, "Safe Mode");
	assert_true(has_label(window, "PluginManager.SafeMode"));
}

static void only_bundled_plugins_lists_skipped_plugins_as_installed(void **)
{
	disable_3p_plugins = true;
	PluginManagerWindow &window = open_window({cached("plugin-on"), cached("plugin-off", false)});
	assert_skipped_rows(window, "--only-bundled-plugins");
	assert_true(has_label(window, "PluginManager.OnlyBundledPlugins"));
}

/* Guard: on a normal start a cached plugin that is gone is still Missing and
 * can be removed. */
static void normal_start_lists_gone_plugins_as_missing(void **)
{
	add_fake("plugin-loaded", true);
	PluginManagerWindow &window = open_window({cached("plugin-gone"), cached("plugin-loaded")});

	Row gone = row_named(window, "plugin-gone");
	assert_true(gone.chips.contains("PluginManager.Status.Missing"));
	assert_string_equal(gone.section.toUtf8().constData(), "PluginManager.Section.Missing.Title");
	assert_non_null(gone.trash);

	Row loaded = row_named(window, "plugin-loaded");
	assert_string_equal(loaded.section.toUtf8().constData(), "PluginManager.Section.Manage.Title");
	assert_null(loaded.trash);
	assert_false(has_label(window, "PluginManager.SafeMode"));
}

/* ---- #14005: removing Missing entries ----------------------------------- */

/* Three cached plugins that are gone (Missing) before two that loaded. */
static std::vector<ModuleInfo> cache_with_missing_entries()
{
	add_fake("plugin-x", true);
	add_fake("plugin-y", true);
	return {cached("ghost-a"), cached("ghost-b"), cached("ghost-c"), cached("plugin-x"), cached("plugin-y")};
}

static void removing_missing_entries_removes_the_clicked_ones(void **)
{
	PluginManagerWindow &window = open_window(cache_with_missing_entries());
	row_named(window, "ghost-a").trash->click();
	row_named(window, "ghost-c").trash->click();

	std::string kept = names(window.getModules());
	if (kept != "ghost-b, plugin-x, plugin-y") {
		fail_msg(
			"removed ghost-a, then ghost-c: the window would save '%s', expected 'ghost-b, plugin-x, plugin-y'",
			kept.c_str());
	}
}

static void toggle_after_a_removal_changes_its_own_plugin(void **)
{
	PluginManagerWindow &window = open_window(cache_with_missing_entries());
	row_named(window, "ghost-a").trash->click();
	row_named(window, "plugin-x").toggle->click();

	std::vector<ModuleInfo> modules = window.getModules();
	const ModuleInfo *x = module_named(modules, "plugin-x");
	const ModuleInfo *y = module_named(modules, "plugin-y");
	assert_non_null(x);
	assert_non_null(y);
	if (x->enabled || !y->enabled) {
		fail_msg("removed ghost-a, then turned plugin-x off: the window would save '%s', expected plugin-x off",
			 names(modules).c_str());
	}
}

/* Guard: turning a loaded plugin off asks for a restart, turning it back on
 * does not. */
static void toggle_asks_for_a_restart(void **)
{
	PluginManagerWindow &window = open_window(cache_with_missing_entries());
	assert_false(window.isEnabledPluginsChanged());

	row_named(window, "plugin-x").toggle->click();
	assert_false(module_named(window.getModules(), "plugin-x")->enabled);
	assert_true(window.isEnabledPluginsChanged());

	row_named(window, "plugin-x").toggle->click();
	assert_true(module_named(window.getModules(), "plugin-x")->enabled);
	assert_false(window.isEnabledPluginsChanged());
}

/* ---- #7270: actionable failure diagnostics ------------------------------- */

static std::vector<std::string> chained_log_lines;

static void chained_log_handler(int, const char *format, va_list args, void *)
{
	char formatted[4096];
	vsnprintf(formatted, sizeof(formatted), format, args);
	moduleLoadLogCaptureObserve(formatted);
	chained_log_lines.emplace_back(formatted);
}

static void load_plugins_attaches_the_loader_error_to_the_failure(void **)
{
	chained_log_lines.clear();
	base_set_log_handler(chained_log_handler, nullptr);
	fake_loader_log_lines = {
		"os_dlopen(/plugins/bad-plugin.so->/plugins/bad-plugin.so): missing dependency\n",
	};
	fake_loader_failures = {"bad-plugin"};

	obs_runtime_module_info info = {};
	ModuleFailureList failures;
	assert_int_equal(loadPluginsByInfo(info, failures), 1);
	assert_int_equal(failures.size(), 1);
	assert_string_equal(failures[0].name.c_str(), "bad-plugin");
	assert_string_equal(failures[0].error.c_str(), "missing dependency");
	assert_int_equal(chained_log_lines.size(), 1);
	assert_string_equal(chained_log_lines[0].c_str(), fake_loader_log_lines[0].c_str());
	log_handler_t restoredHandler = nullptr;
	void *restoredParam = nullptr;
	base_get_log_handler(&restoredHandler, &restoredParam);
	assert_ptr_equal(restoredHandler, chained_log_handler);
	assert_null(restoredParam);
}

static void unix_loader_error_is_attributed_to_the_failed_module(void **)
{
	const std::vector<std::string> lines{
		"os_dlopen(/home/user/.local/share/obs-studio/plugins/obs-multi-rtmp/obs-multi-rtmp.so->"
		"/home/user/.local/share/obs-studio/plugins/obs-multi-rtmp/obs-multi-rtmp.so): "
		"libQt6WebEngineWidgets.so.6: cannot open shared object file: No such file or directory\n",
	};

	const std::string detail = module_load_diagnostic("obs-multi-rtmp", lines);
	assert_string_equal(detail.c_str(),
			    "libQt6WebEngineWidgets.so.6: cannot open shared object file: No such file or directory");
}

static void unix_loader_error_matches_a_lib_prefix(void **)
{
	const std::vector<std::string> lines{
		"os_dlopen(/plugins/liblegacy-plugin.so->/plugins/liblegacy-plugin.so): missing dependency\n",
	};

	const std::string detail = module_load_diagnostic("legacy-plugin", lines);
	assert_string_equal(detail.c_str(), "missing dependency");
}

static void windows_loader_error_is_attributed_to_the_failed_module(void **)
{
	const std::vector<std::string> lines{
		"LoadLibrary failed for 'C:\\Users\\user\\obs-plugins\\win-plugin.dll': "
		"The specified module could not be found. (126)",
	};

	const std::string detail = module_load_diagnostic("win-plugin", lines);
	assert_string_equal(detail.c_str(), "The specified module could not be found. (126)");
}

static void module_open_failure_falls_back_to_its_module_error(void **)
{
	const std::vector<std::string> lines{
		"Failed to load module file '/config/obs-studio/plugins/legacy-plugin/bin/64bit/legacy-plugin.so', "
		"not an OBS plugin",
	};

	const std::string detail = module_load_diagnostic("legacy-plugin", lines);
	assert_string_equal(detail.c_str(), "not an OBS plugin");
}

static void unknown_module_open_failure_is_attributed_to_the_failed_module(void **)
{
	const std::vector<std::string> lines{
		"Failed to load module file '/plugins/legacy-plugin.so' (unknown error)",
	};

	const std::string detail = module_load_diagnostic("legacy-plugin", lines);
	assert_string_equal(detail.c_str(), "unknown error");
}

static void loader_errors_for_other_modules_are_not_attributed(void **)
{
	const std::vector<std::string> lines{
		"os_dlopen(/plugins/other-plugin.so->/plugins/other-plugin.so): missing dependency\n",
	};

	assert_true(module_load_diagnostic("bad-plugin", lines).empty());
}

static void exact_binary_names_win_over_lib_aliases(void **)
{
	const std::vector<std::string> lines{
		"os_dlopen(/plugins/libbad-plugin.so->/plugins/libbad-plugin.so): alias error\n",
		"os_dlopen(/plugins/bad-plugin.so->/plugins/bad-plugin.so): exact error\n",
	};

	const std::string detail = module_load_diagnostic("bad-plugin", lines);
	assert_string_equal(detail.c_str(), "exact error");
}

static void exact_names_win_across_diagnostic_formats(void **)
{
	chained_log_lines.clear();
	base_set_log_handler(chained_log_handler, nullptr);
	fake_loader_log_lines = {
		"os_dlopen(/plugins/libfoo.so->/plugins/libfoo.so): loader alias error\n",
		"Failed to load module file '/plugins/foo.so', incompatible version",
	};
	fake_loader_failures = {"foo", "libfoo"};

	obs_runtime_module_info info = {};
	ModuleFailureList failures;
	assert_int_equal(loadPluginsByInfo(info, failures), 2);
	assert_int_equal(failures.size(), 2);
	assert_string_equal(failures[0].name.c_str(), "foo");
	assert_string_equal(failures[0].error.c_str(), "incompatible version");
	assert_string_equal(failures[1].name.c_str(), "libfoo");
	assert_string_equal(failures[1].error.c_str(), "loader alias error");
}

static void ancestor_directories_do_not_match_module_names(void **)
{
	const std::vector<std::string> lines{
		"os_dlopen(/config/obs-studio/plugins/other/other.so->"
		"/config/obs-studio/plugins/other/other.so): other error\n",
	};

	assert_true(module_load_diagnostic("plugins", lines).empty());
}

static void apostrophes_do_not_break_windows_paths(void **)
{
	const std::vector<std::string> lines{
		"LoadLibrary failed for 'C:\\Users\\O'Brien\\obs-plugins\\win-plugin.dll': "
		"The specified module could not be found. (126)",
	};

	const std::string detail = module_load_diagnostic("win-plugin", lines);
	assert_string_equal(detail.c_str(), "The specified module could not be found. (126)");
}

static void apostrophes_do_not_break_module_open_paths(void **)
{
	const std::vector<std::string> lines{
		"Failed to load module file '/home/o'brien/plugins/legacy-plugin.so', not an OBS plugin",
	};

	const std::string detail = module_load_diagnostic("legacy-plugin", lines);
	assert_string_equal(detail.c_str(), "not an OBS plugin");
}

static void concurrent_logging_is_forwarded_once_without_cross_thread_capture(void **)
{
	chained_log_lines.clear();
	base_set_log_handler(chained_log_handler, nullptr);
	fake_loader_action = [] {
		blog(LOG_WARNING, "%s", "os_dlopen(/plugins/bad-plugin.so->/plugins/bad-plugin.so): main error\n");
		std::thread worker([] {
			blog(LOG_WARNING, "%s",
			     "os_dlopen(/plugins/other-plugin.so->/plugins/other-plugin.so): concurrent error\n");
			blog(LOG_WARNING, "%s", "ordinary concurrent log");
		});
		worker.join();
	};
	fake_loader_failures = {"bad-plugin"};

	obs_runtime_module_info info = {};
	ModuleFailureList failures;
	assert_int_equal(loadPluginsByInfo(info, failures), 1);
	assert_int_equal(failures.size(), 1);
	assert_string_equal(failures[0].error.c_str(), "main error");
	assert_int_equal(chained_log_lines.size(), 3);
	for (const std::string &line : chained_log_lines) {
		assert_int_equal(std::count(chained_log_lines.begin(), chained_log_lines.end(), line), 1);
	}
}

static void diagnostics_do_not_cross_load_batches(void **)
{
	chained_log_lines.clear();
	base_set_log_handler(chained_log_handler, nullptr);
	obs_runtime_module_info info = {};

	fake_loader_log_lines = {
		"os_dlopen(/plugins/bad-plugin.so->/plugins/bad-plugin.so): first error\n",
	};
	fake_loader_failures = {"bad-plugin"};
	ModuleFailureList firstFailures;
	assert_int_equal(loadPluginsByInfo(info, firstFailures), 1);
	assert_string_equal(firstFailures[0].error.c_str(), "first error");

	fake_loader_log_lines = {
		"os_dlopen(/plugins/other-plugin.so->/plugins/other-plugin.so): second error\n",
	};
	fake_loader_failures = {"other-plugin"};
	ModuleFailureList secondFailures;
	assert_int_equal(loadPluginsByInfo(info, secondFailures), 1);
	assert_string_equal(secondFailures[0].error.c_str(), "second error");
}

static void failed_module_row_shows_the_load_error(void **)
{
	const std::string error = "libQt6WebEngineWidgets.so.6: cannot open shared object file";
	PluginManagerWindow &window = open_window_with_failures({}, {{"bad-plugin", error}});

	Row row = row_named(window, "bad-plugin");
	assert_true(row.chips.contains("PluginManager.Status.Error"));
	assert_string_equal(row.section.toUtf8().constData(), "PluginManager.Section.Errors.Title");
	assert_true(has_label_containing(window, QString::fromStdString(error)));
}

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(core_only_load_reports_success, setup, teardown),
		cmocka_unit_test_setup_teardown(full_load_reports_plugin_failures, setup, teardown),
		cmocka_unit_test_setup_teardown(safe_mode_lists_skipped_plugins_as_installed, setup, teardown),
		cmocka_unit_test_setup_teardown(only_bundled_plugins_lists_skipped_plugins_as_installed, setup,
						teardown),
		cmocka_unit_test_setup_teardown(normal_start_lists_gone_plugins_as_missing, setup, teardown),
		cmocka_unit_test_setup_teardown(removing_missing_entries_removes_the_clicked_ones, setup, teardown),
		cmocka_unit_test_setup_teardown(toggle_after_a_removal_changes_its_own_plugin, setup, teardown),
		cmocka_unit_test_setup_teardown(toggle_asks_for_a_restart, setup, teardown),
		cmocka_unit_test_setup_teardown(load_plugins_attaches_the_loader_error_to_the_failure, setup, teardown),
		cmocka_unit_test_setup_teardown(unix_loader_error_is_attributed_to_the_failed_module, setup, teardown),
		cmocka_unit_test_setup_teardown(unix_loader_error_matches_a_lib_prefix, setup, teardown),
		cmocka_unit_test_setup_teardown(windows_loader_error_is_attributed_to_the_failed_module, setup,
						teardown),
		cmocka_unit_test_setup_teardown(module_open_failure_falls_back_to_its_module_error, setup, teardown),
		cmocka_unit_test_setup_teardown(unknown_module_open_failure_is_attributed_to_the_failed_module, setup,
						teardown),
		cmocka_unit_test_setup_teardown(loader_errors_for_other_modules_are_not_attributed, setup, teardown),
		cmocka_unit_test_setup_teardown(exact_binary_names_win_over_lib_aliases, setup, teardown),
		cmocka_unit_test_setup_teardown(exact_names_win_across_diagnostic_formats, setup, teardown),
		cmocka_unit_test_setup_teardown(ancestor_directories_do_not_match_module_names, setup, teardown),
		cmocka_unit_test_setup_teardown(apostrophes_do_not_break_windows_paths, setup, teardown),
		cmocka_unit_test_setup_teardown(apostrophes_do_not_break_module_open_paths, setup, teardown),
		cmocka_unit_test_setup_teardown(concurrent_logging_is_forwarded_once_without_cross_thread_capture,
						setup, teardown),
		cmocka_unit_test_setup_teardown(diagnostics_do_not_cross_load_batches, setup, teardown),
		cmocka_unit_test_setup_teardown(failed_module_row_shows_the_load_error, setup, teardown),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
