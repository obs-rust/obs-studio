#include "../settings/SettingsTabState.hpp"

#include <QApplication>
#include <QCheckBox>
#include <QComboBox>
#include <QDialog>
#include <QLineEdit>
#include <QListWidget>
#include <QStackedWidget>

#include <array>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <string>

namespace {

using SettingsTabPolicy::Bit;
using SettingsTabPolicy::kAllTabsMask;
using SettingsTabPolicy::kInitialTabsMask;
using SettingsTabPolicy::kTabCount;
using SettingsTabPolicy::Tab;
using SettingsTabPolicy::TabInitState;

int failures = 0;

void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

struct MockConfig {
	std::string language = "en-US";
	std::string theme = "Yami";
	std::string service = "Twitch";
	std::string outputMode = "Advanced";
	std::string outputEncoder = "ffmpeg_nvenc";
	std::string audioChannelSetup = "5.1";
	std::string videoOutputRes = "1920x1080";
	std::string hotkeyStart = "F9";
	std::string a11yPreset = "Default";
	std::string advBindIp = "default";
	bool advBrowserHwAccel = true;
	bool youtubeDockActive = true;
	bool themeApplied = true;
};

/* Offscreen Qt dialog harness mirroring OBSBasicSettings tab lifecycle,
 * widget hydration, SetPage(), SaveSettings(), LoadSettings(), and cross-tab
 * interactions against SettingsTabPolicy::TabInitState. */
class LazySettingsHarness : public QDialog {
public:
	MockConfig &config;
	TabInitState tabState;
	std::array<bool, kTabCount> changed = {};
	std::array<int, kTabCount> initCount = {};
	std::array<int, kTabCount> reloadCount = {};
	std::array<int, kTabCount> saveCount = {};
	int pageIndex = 0;
	bool loading = true;
	bool restartRequired = false;
	bool outputValidationBlockedClose = false;
	bool youtubeDockTornDown = false;
	bool themeRolledBack = false;
	bool simulatedThemeChanged = false;
	int audioSourceReloads = 0;
	int hotkeyReloads = 0;

	QListWidget *listWidget = nullptr;
	QStackedWidget *settingsPages = nullptr;
	QComboBox *language = nullptr;
	QComboBox *theme = nullptr;
	QComboBox *service = nullptr;
	QComboBox *outputMode = nullptr;
	QComboBox *outputEncoder = nullptr;
	QComboBox *channelSetup = nullptr;
	QLineEdit *outputResolution = nullptr;
	QLineEdit *hotkeyStart = nullptr;
	QComboBox *a11yPreset = nullptr;
	QComboBox *bindIp = nullptr;
	QCheckBox *browserHwAccel = nullptr;

	int prevLangIndex = -1;
	int prevChannelIndex = -1;
	bool prevBrowserHwAccel = false;

	explicit LazySettingsHarness(MockConfig &cfg) : config(cfg)
	{
		listWidget = new QListWidget(this);
		settingsPages = new QStackedWidget(this);
		for (size_t i = 0; i < kTabCount; ++i) {
			listWidget->addItem(QString::number(i));
			settingsPages->addWidget(new QWidget(settingsPages));
		}

		language = new QComboBox(settingsPages->widget(static_cast<int>(Tab::General)));
		theme = new QComboBox(settingsPages->widget(static_cast<int>(Tab::Appearance)));
		service = new QComboBox(settingsPages->widget(static_cast<int>(Tab::Stream)));
		outputMode = new QComboBox(settingsPages->widget(static_cast<int>(Tab::Output)));
		outputEncoder = new QComboBox(settingsPages->widget(static_cast<int>(Tab::Output)));
		channelSetup = new QComboBox(settingsPages->widget(static_cast<int>(Tab::Audio)));
		outputResolution = new QLineEdit(settingsPages->widget(static_cast<int>(Tab::Video)));
		hotkeyStart = new QLineEdit(settingsPages->widget(static_cast<int>(Tab::Hotkeys)));
		a11yPreset = new QComboBox(settingsPages->widget(static_cast<int>(Tab::Accessibility)));
		bindIp = new QComboBox(settingsPages->widget(static_cast<int>(Tab::Advanced)));
		browserHwAccel = new QCheckBox(settingsPages->widget(static_cast<int>(Tab::Advanced)));

		QObject::connect(listWidget, &QListWidget::currentRowChanged, settingsPages,
				 &QStackedWidget::setCurrentIndex);
		QObject::connect(listWidget, &QListWidget::itemSelectionChanged, this, [this]() {
			const int row = listWidget->currentRow();
			if (loading || row == pageIndex || row < 0 || row >= static_cast<int>(kTabCount)) {
				return;
			}
			EnsurePageInitialized(row);
			pageIndex = row;
		});

		listWidget->setCurrentRow(0);

		/* The real constructor's open sequence (OBSBasicSettings.cpp.hpp):
		 * it initializes ONLY kInitialTabsMask and must leave `loading`
		 * cleared itself (#6948). */
		SettingsTabPolicy::OpenInitialTabs(loading, [this](int page) { EnsurePageInitialized(page); });
	}

	void EnsurePageInitialized(int page)
	{
		if (page < 0 || page >= static_cast<int>(kTabCount)) {
			return;
		}
		const auto tab = static_cast<Tab>(page);
		if (!tabState.TryBeginInit(tab)) {
			return;
		}
		SettingsTabPolicy::ScopedLoading loadingGuard(loading);
		initCount[static_cast<size_t>(page)]++;
		LoadTab(tab);
	}

	void SetPage(int page)
	{
		if (page < 0 || page >= static_cast<int>(kTabCount)) {
			return;
		}
		EnsurePageInitialized(page);
		if (listWidget->currentRow() != page) {
			listWidget->setCurrentRow(page);
		}
		pageIndex = page;
	}

	void LoadTab(Tab tab)
	{
		const size_t idx = static_cast<size_t>(tab);
		reloadCount[idx]++;
		switch (tab) {
		case Tab::General:
			language->clear();
			language->addItems({"en-US", "de-DE", "ja-JP"});
			language->setCurrentText(QString::fromStdString(config.language));
			prevLangIndex = language->currentIndex();
			break;
		case Tab::Appearance:
			theme->clear();
			theme->addItems({"Yami", "System", "Dark"});
			theme->setCurrentText(QString::fromStdString(config.theme));
			break;
		case Tab::Stream:
			service->clear();
			service->addItems({"Custom...", "Twitch", "YouTube - RTMPS", "Facebook Live"});
			service->setCurrentText(QString::fromStdString(config.service));
			break;
		case Tab::Output:
			outputMode->clear();
			outputMode->addItems({"Simple", "Advanced"});
			outputMode->setCurrentText(QString::fromStdString(config.outputMode));
			outputEncoder->clear();
			outputEncoder->addItems({"obs_x264", "ffmpeg_nvenc", "obs_qsv11"});
			outputEncoder->setCurrentText(QString::fromStdString(config.outputEncoder));
			break;
		case Tab::Audio:
			channelSetup->clear();
			channelSetup->addItems({"Mono", "Stereo", "5.1", "7.1"});
			channelSetup->setCurrentText(QString::fromStdString(config.audioChannelSetup));
			prevChannelIndex = channelSetup->currentIndex();
			break;
		case Tab::Video:
			outputResolution->setText(QString::fromStdString(config.videoOutputRes));
			break;
		case Tab::Hotkeys:
			hotkeyStart->setText(QString::fromStdString(config.hotkeyStart));
			break;
		case Tab::Accessibility:
			a11yPreset->clear();
			a11yPreset->addItems({"Default", "ColorBlind1", "Custom"});
			a11yPreset->setCurrentText(QString::fromStdString(config.a11yPreset));
			break;
		case Tab::Advanced:
			bindIp->clear();
			bindIp->addItems({"default", "127.0.0.1"});
			bindIp->setCurrentText(QString::fromStdString(config.advBindIp));
			browserHwAccel->setChecked(config.advBrowserHwAccel);
			prevBrowserHwAccel = browserHwAccel->isChecked();
			break;
		case Tab::Count:
			break;
		}
	}

	bool QueryAllowedToClose()
	{
		if (!tabState.ShouldValidateOutputOnClose()) {
			return true;
		}
		if (outputEncoder->currentIndex() == -1) {
			outputValidationBlockedClose = true;
			return false;
		}
		return true;
	}

	void UpdateYouTubeAppDockSettings()
	{
		if (!tabState.ShouldUpdateYouTubeDock()) {
			return;
		}
		if (service->currentText() != "YouTube - RTMPS" && config.youtubeDockActive) {
			youtubeDockTornDown = true;
			config.youtubeDockActive = false;
		}
	}

	void SaveSettings()
	{
		for (size_t i = 0; i < kTabCount; ++i) {
			const auto tab = static_cast<Tab>(i);
			if (!tabState.ShouldSave(tab, changed[i])) {
				continue;
			}
			saveCount[i]++;
			switch (tab) {
			case Tab::General:
				config.language = language->currentText().toStdString();
				break;
			case Tab::Appearance:
				config.theme = theme->currentText().toStdString();
				break;
			case Tab::Stream:
				config.service = service->currentText().toStdString();
				break;
			case Tab::Output:
				config.outputMode = outputMode->currentText().toStdString();
				config.outputEncoder = outputEncoder->currentText().toStdString();
				break;
			case Tab::Audio:
				config.audioChannelSetup = channelSetup->currentText().toStdString();
				break;
			case Tab::Video:
				config.videoOutputRes = outputResolution->text().toStdString();
				break;
			case Tab::Hotkeys:
				config.hotkeyStart = hotkeyStart->text().toStdString();
				break;
			case Tab::Accessibility:
				config.a11yPreset = a11yPreset->currentText().toStdString();
				break;
			case Tab::Advanced:
				config.advBindIp = bindIp->currentText().toStdString();
				config.advBrowserHwAccel = browserHwAccel->isChecked();
				break;
			case Tab::Count:
				break;
			}
		}

		const bool langChanged = tabState.ShouldCheckLangRestart() &&
					 (language->currentIndex() != prevLangIndex);
		const bool audioRestart = tabState.ShouldCheckAudioRestart() &&
					  (channelSetup->currentIndex() != prevChannelIndex);
		const bool browserRestart = tabState.ShouldCheckBrowserHWAccelRestart() &&
					    (browserHwAccel->isChecked() != prevBrowserHwAccel);
		restartRequired = langChanged || audioRestart || browserRestart;
	}

	void LoadSettings(bool changedOnly)
	{
		const bool prevLoading = loading;
		loading = true;
		for (size_t i = 0; i < kTabCount; ++i) {
			const auto tab = static_cast<Tab>(i);
			if (tabState.ShouldReload(tab, changedOnly, changed[i])) {
				LoadTab(tab);
			}
		}
		loading = prevLoading;
	}

	void DiscardAndCancel()
	{
		if (tabState.ShouldRestoreThemeOnDiscard() && simulatedThemeChanged) {
			themeRolledBack = true;
		}
		LoadSettings(true);
		changed.fill(false);
	}

	void Apply()
	{
		if (!QueryAllowedToClose()) {
			return;
		}
		SaveSettings();
		UpdateYouTubeAppDockSettings();
		changed.fill(false);
	}

	/* Cross-tab helpers mirroring OBSBasicSettings interactions. */
	void OnStreamServiceChanged(const QString &newService, bool enforcesResFps)
	{
		EnsurePageInitialized(static_cast<int>(Tab::Stream));
		service->setCurrentText(newService);
		changed[static_cast<size_t>(Tab::Stream)] = true;
		/* Codec compatibility check requires Output tab hydrated on demand. */
		EnsurePageInitialized(static_cast<int>(Tab::Output));
		if (enforcesResFps) {
			EnsurePageInitialized(static_cast<int>(Tab::Video));
		}
	}

	void OnAudioSpeakerLayoutChanged(const QString &newLayout)
	{
		EnsurePageInitialized(static_cast<int>(Tab::Audio));
		channelSetup->setCurrentText(newLayout);
		changed[static_cast<size_t>(Tab::Audio)] = true;
		/* SpeakerLayoutChanged updates Output bitrate combos on demand. */
		EnsurePageInitialized(static_cast<int>(Tab::Output));
	}

	void OnLiveObsAudioSourceSignal()
	{
		if (tabState.ShouldHandleAudioSourceReload()) {
			audioSourceReloads++;
		}
	}

	void OnLiveObsHotkeySignal()
	{
		if (tabState.ShouldHandleHotkeyReload()) {
			hotkeyReloads++;
		}
	}
};

void test_open_initializes_only_active_tab()
{
	check(kInitialTabsMask == Bit(Tab::General), "initial tab mask initializes only General on open");

	MockConfig cfg;
	LazySettingsHarness dlg(cfg);

	check(dlg.tabState.InitializedCount() == 1, "opening Settings initializes exactly 1 tab (General)");
	check(dlg.tabState.IsInitialized(Tab::General), "General tab is initialized on open");
	check(!dlg.tabState.IsInitialized(Tab::Appearance), "Appearance tab is deferred on open");
	check(!dlg.tabState.IsInitialized(Tab::Stream), "Stream tab is deferred on open");
	check(!dlg.tabState.IsInitialized(Tab::Output), "Output tab is deferred on open");
	check(!dlg.tabState.IsInitialized(Tab::Audio), "Audio tab is deferred on open");
	check(!dlg.tabState.IsInitialized(Tab::Video), "Video tab is deferred on open");
	check(!dlg.tabState.IsInitialized(Tab::Hotkeys), "Hotkeys tab is deferred on open");
	check(!dlg.tabState.IsInitialized(Tab::Accessibility), "Accessibility tab is deferred on open");
	check(!dlg.tabState.IsInitialized(Tab::Advanced), "Advanced tab is deferred on open");

	check(dlg.initCount[static_cast<size_t>(Tab::General)] == 1, "General init ran once");
	for (size_t i = 1; i < kTabCount; ++i) {
		check(dlg.initCount[i] == 0, "deferred tab initializer has not run on open");
	}
}

/* #6948: the page list ignores clicks while `loading` is set, so a dialog
 * that leaves it set after opening never initializes another tab. */
void test_open_ends_loading_so_clicks_initialize_tabs()
{
	MockConfig cfg;
	LazySettingsHarness dlg(cfg);

	check(!dlg.loading, "opening Settings clears the loading flag");

	dlg.listWidget->setCurrentRow(static_cast<int>(Tab::Stream));
	check(dlg.tabState.IsInitialized(Tab::Stream), "clicking Stream after open initializes it");
	check(dlg.service->currentText() == QString::fromStdString(cfg.service),
	      "clicking Stream after open shows the configured service");
	check(!dlg.loading, "initializing a clicked tab leaves the loading flag cleared");

	bool flag = false;
	{
		SettingsTabPolicy::ScopedLoading outer(flag);
		check(flag, "ScopedLoading sets the flag");
		{
			SettingsTabPolicy::ScopedLoading inner(flag);
			check(flag, "nested ScopedLoading keeps the flag set");
		}
		check(flag, "nested ScopedLoading restores the outer value");
	}
	check(!flag, "ScopedLoading restores the previous value");
}

void test_save_skips_unvisited_tabs_and_preserves_config()
{
	/* Direct bitmask guard assertions when only General is initialized. */
	{
		TabInitState onlyGeneral{Bit(Tab::General)};
		check(onlyGeneral.ShouldSave(Tab::General, true), "ShouldSave allows initialized dirty General");
		check(!onlyGeneral.ShouldSave(Tab::General, false), "ShouldSave skips initialized clean General");
		check(!onlyGeneral.ShouldSave(Tab::Output, true),
		      "ShouldSave blocks unvisited Output even if marked dirty");
		check(!onlyGeneral.ShouldSave(Tab::Stream, true),
		      "ShouldSave blocks unvisited Stream even if marked dirty");
		check(!onlyGeneral.ShouldSave(Tab::Audio, true),
		      "ShouldSave blocks unvisited Audio even if marked dirty");
		check(!onlyGeneral.ShouldSave(Tab::Advanced, true),
		      "ShouldSave blocks unvisited Advanced even if marked dirty");
		check(!onlyGeneral.ShouldValidateOutputOnClose(), "ShouldValidateOutputOnClose skips unvisited Output");
		check(!onlyGeneral.ShouldUpdateYouTubeDock(), "ShouldUpdateYouTubeDock skips unvisited Stream");
		check(!onlyGeneral.ShouldRestoreThemeOnDiscard(),
		      "ShouldRestoreThemeOnDiscard skips unvisited Appearance");
		check(onlyGeneral.ShouldCheckLangRestart(), "ShouldCheckLangRestart checks initialized General");
		check(!onlyGeneral.ShouldCheckAudioRestart(), "ShouldCheckAudioRestart skips unvisited Audio");
		check(!onlyGeneral.ShouldCheckBrowserHWAccelRestart(),
		      "ShouldCheckBrowserHWAccelRestart skips unvisited Advanced");
	}

	MockConfig cfg;
	cfg.service = "YouTube - RTMPS";
	cfg.youtubeDockActive = true;
	cfg.outputMode = "Advanced";
	cfg.outputEncoder = "ffmpeg_nvenc";
	cfg.audioChannelSetup = "5.1";
	cfg.advBindIp = "127.0.0.1";
	cfg.advBrowserHwAccel = true;

	LazySettingsHarness dlg(cfg);

	/* Even if a stray dirty flag were set on unvisited tabs, SaveSettings MUST NOT
	 * read uninitialized empty widgets or clobber saved config. */
	dlg.changed[static_cast<size_t>(Tab::Output)] = true;
	dlg.changed[static_cast<size_t>(Tab::Stream)] = true;
	dlg.changed[static_cast<size_t>(Tab::Audio)] = true;
	dlg.changed[static_cast<size_t>(Tab::Advanced)] = true;
	dlg.changed[static_cast<size_t>(Tab::Appearance)] = true;

	/* Edit General only. */
	dlg.language->setCurrentText("de-DE");
	dlg.changed[static_cast<size_t>(Tab::General)] = true;

	check(dlg.QueryAllowedToClose(), "QueryAllowedToClose does not block when Output is unvisited");
	check(!dlg.outputValidationBlockedClose, "unvisited empty Output encoder combo does not trigger missing-codec");

	dlg.Apply();

	check(cfg.language == "de-DE", "visited General change saved");
	check(cfg.outputMode == "Advanced" && cfg.outputEncoder == "ffmpeg_nvenc",
	      "unvisited Output config preserved untouched");
	check(cfg.service == "YouTube - RTMPS", "unvisited Stream config preserved untouched");
	check(cfg.youtubeDockActive && !dlg.youtubeDockTornDown,
	      "unvisited Stream does not tear down active YouTube dock");
	check(cfg.audioChannelSetup == "5.1", "unvisited Audio config preserved untouched");
	check(cfg.advBindIp == "127.0.0.1" && cfg.advBrowserHwAccel, "unvisited Advanced config preserved untouched");
	check(dlg.saveCount[static_cast<size_t>(Tab::General)] == 1, "General saved once");
	check(dlg.saveCount[static_cast<size_t>(Tab::Output)] == 0, "unvisited Output never saved");
	check(dlg.saveCount[static_cast<size_t>(Tab::Stream)] == 0, "unvisited Stream never saved");
	check(dlg.saveCount[static_cast<size_t>(Tab::Audio)] == 0, "unvisited Audio never saved");
	check(dlg.saveCount[static_cast<size_t>(Tab::Advanced)] == 0, "unvisited Advanced never saved");

	/* Restart check must not falsely trigger from uninitialized Audio/Advanced widgets
	 * when General language is unchanged. */
	MockConfig cfg2;
	cfg2.advBrowserHwAccel = true;
	LazySettingsHarness dlg2(cfg2);
	dlg2.Apply();
	check(!dlg2.restartRequired, "Apply without changes does not trigger restart from unvisited tabs");
}

void test_visit_initializes_once_and_saves_cleanly()
{
	MockConfig cfg;
	LazySettingsHarness dlg(cfg);

	/* Visit Output via listWidget selection (mirrors user click). */
	dlg.listWidget->setCurrentRow(static_cast<int>(Tab::Output));
	check(dlg.tabState.IsInitialized(Tab::Output), "Output initialized on first visit");
	check(dlg.initCount[static_cast<size_t>(Tab::Output)] == 1, "Output initializer called once");
	check(dlg.tabState.InitializedCount() == 2, "only General + Output initialized");

	/* Switch away and revisit Output: initializer must NOT run a second time. */
	dlg.listWidget->setCurrentRow(static_cast<int>(Tab::General));
	dlg.listWidget->setCurrentRow(static_cast<int>(Tab::Output));
	check(dlg.initCount[static_cast<size_t>(Tab::Output)] == 1, "revisiting Output does not re-initialize");

	/* Programmatic tab jump via SetPage(). */
	dlg.SetPage(static_cast<int>(Tab::Advanced));
	check(dlg.tabState.IsInitialized(Tab::Advanced), "SetPage initializes target tab on demand");
	check(dlg.initCount[static_cast<size_t>(Tab::Advanced)] == 1, "Advanced initializer called once");
	check(dlg.settingsPages->currentIndex() == static_cast<int>(Tab::Advanced), "SetPage switches active page");

	/* Re-calling SetPage() on an already-initialized tab is idempotent. */
	dlg.SetPage(static_cast<int>(Tab::Advanced));
	check(dlg.initCount[static_cast<size_t>(Tab::Advanced)] == 1, "SetPage on visited tab is idempotent");

	/* Modify visited Output and Advanced tabs and save. */
	dlg.outputEncoder->setCurrentText("obs_x264");
	dlg.changed[static_cast<size_t>(Tab::Output)] = true;
	dlg.bindIp->setCurrentText("127.0.0.1");
	dlg.browserHwAccel->setChecked(false);
	dlg.changed[static_cast<size_t>(Tab::Advanced)] = true;

	dlg.Apply();

	check(cfg.outputEncoder == "obs_x264", "visited Output edit saved cleanly");
	check(cfg.advBindIp == "127.0.0.1" && !cfg.advBrowserHwAccel, "visited Advanced edit saved cleanly");
	check(dlg.restartRequired, "visited Advanced browserHWAccel toggle sets restartRequired");
	check(!dlg.tabState.IsInitialized(Tab::Audio), "unvisited Audio stayed uninitialized after Apply");

	/* Re-opening Settings starts fresh with only General initialized and sees saved values on visit. */
	LazySettingsHarness reopened(cfg);
	check(reopened.tabState.InitializedCount() == 1, "reopened Settings starts lazy with only General");
	reopened.SetPage(static_cast<int>(Tab::Output));
	check(reopened.outputEncoder->currentText() == "obs_x264", "reopened Output loads saved value");
}

void test_cross_tab_dependencies_and_reset_discard()
{
	MockConfig cfg;
	LazySettingsHarness dlg(cfg);

	/* Live OBS signals ignore unvisited Audio and Hotkeys tabs. */
	dlg.OnLiveObsAudioSourceSignal();
	dlg.OnLiveObsHotkeySignal();
	check(dlg.audioSourceReloads == 0, "source_create signal skipped when Audio tab is unvisited");
	check(dlg.hotkeyReloads == 0, "hotkey_register signal skipped when Hotkeys tab is unvisited");

	/* Cancel/Discard without visiting Appearance must not attempt theme rollback. */
	dlg.simulatedThemeChanged = true;
	dlg.DiscardAndCancel();
	check(!dlg.themeRolledBack, "Cancel without visiting Appearance skips theme rollback");
	check(dlg.tabState.InitializedCount() == 1, "LoadSettings(changedOnly=true) never hydrates unvisited tabs");

	/* Stream service change initializes Output on demand (codec compatibility) and
	 * Video only when the service enforces res/FPS limits. */
	dlg.OnStreamServiceChanged("YouTube - RTMPS", false);
	check(dlg.tabState.IsInitialized(Tab::Stream), "Stream initialized");
	check(dlg.tabState.IsInitialized(Tab::Output), "Stream service change hydrates Output on demand");
	check(!dlg.tabState.IsInitialized(Tab::Video), "Stream service without res/FPS limits does not hydrate Video");

	dlg.OnStreamServiceChanged("Facebook Live", true);
	check(dlg.tabState.IsInitialized(Tab::Video), "Stream service with res/FPS limits hydrates Video on demand");

	/* Audio speaker layout change initializes Output on demand (fresh dialog). */
	LazySettingsHarness dlg2(cfg);
	dlg2.OnAudioSpeakerLayoutChanged("Stereo");
	check(dlg2.tabState.IsInitialized(Tab::Audio), "Audio initialized");
	check(dlg2.tabState.IsInitialized(Tab::Output), "Audio speaker layout change hydrates Output on demand");

	/* Live signals run once their owning tabs are visited. */
	dlg2.OnLiveObsAudioSourceSignal();
	check(dlg2.audioSourceReloads == 1, "source_create signal reloads once Audio tab is visited");
	dlg2.SetPage(static_cast<int>(Tab::Hotkeys));
	dlg2.OnLiveObsHotkeySignal();
	check(dlg2.hotkeyReloads == 1, "hotkey_register signal reloads once Hotkeys tab is visited");

	/* LoadSettings(changedOnly=false) reloads only already-initialized tabs. */
	const int prevVideoReloads = dlg2.reloadCount[static_cast<size_t>(Tab::Video)];
	const int prevAudioReloads = dlg2.reloadCount[static_cast<size_t>(Tab::Audio)];
	dlg2.LoadSettings(false);
	check(dlg2.reloadCount[static_cast<size_t>(Tab::Video)] == prevVideoReloads,
	      "LoadSettings(false) skips unvisited Video");
	check(dlg2.reloadCount[static_cast<size_t>(Tab::Audio)] == prevAudioReloads + 1,
	      "LoadSettings(false) reloads visited Audio");
}

void measure_open_cost()
{
	/* Honest microbenchmark of dialog construction + tab hydration calls:
	 * eager (all 9 tabs) vs lazy (active General tab only). */
	constexpr int kIterations = 50;
	MockConfig cfg;

	auto t0 = std::chrono::steady_clock::now();
	size_t eagerInits = 0;
	for (int i = 0; i < kIterations; ++i) {
		LazySettingsHarness dlg(cfg);
		for (size_t page = 0; page < kTabCount; ++page) {
			dlg.EnsurePageInitialized(static_cast<int>(page));
		}
		eagerInits += dlg.tabState.InitializedCount();
	}
	auto t1 = std::chrono::steady_clock::now();

	size_t lazyInits = 0;
	for (int i = 0; i < kIterations; ++i) {
		LazySettingsHarness dlg(cfg);
		lazyInits += dlg.tabState.InitializedCount();
	}
	auto t2 = std::chrono::steady_clock::now();

	const double eagerUs = std::chrono::duration<double, std::micro>(t1 - t0).count() / kIterations;
	const double lazyUs = std::chrono::duration<double, std::micro>(t2 - t1).count() / kIterations;

	std::printf("test_settings_lazy_tabs: eager_tabs_per_open=%.1f lazy_tabs_per_open=%.1f "
		    "eager_open_us=%.1f lazy_open_us=%.1f\n",
		    static_cast<double>(eagerInits) / kIterations, static_cast<double>(lazyInits) / kIterations,
		    eagerUs, lazyUs);
}

} // namespace

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	test_open_initializes_only_active_tab();
	test_open_ends_loading_so_clicks_initialize_tabs();
	test_save_skips_unvisited_tabs_and_preserves_config();
	test_visit_initializes_once_and_saves_cleanly();
	test_cross_tab_dependencies_and_reset_discard();
	measure_open_cost();

	if (failures != 0) {
		std::fprintf(stderr, "test_settings_lazy_tabs: %d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_settings_lazy_tabs: ok");
	return 0;
}
