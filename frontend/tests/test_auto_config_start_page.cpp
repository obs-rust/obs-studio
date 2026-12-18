// Exercise the same generated form on first launch and when Tools opens a fresh wizard.
#include "../wizards/AutoConfigStartForm.hpp"
#include "../wizards/AutoConfigResultsForm.hpp"
#include "ui_AutoConfigVideoPage.h"
#include "frontend/tests/foreign_display.hpp"

#include <QApplication>
#include <QCheckBox>
#include <QFile>
#include <QRadioButton>
#include <QSettings>
#include <QPushButton>
#include <QTemporaryDir>
#include <QTextCursor>
#include <QTextDocument>
#include <QTranslator>
#include <QWizard>

class EnglishLocale final : public QTranslator {
	QSettings strings{FRONTEND_LOCALE, QSettings::IniFormat};

public:
	bool isEmpty() const override { return false; }
	QString translate(const char *, const char *key, const char *, int) const override
	{
		return strings.value(key).toString();
	}
};

static void checkUsageCheckboxes()
{
	QWizardPage page;
	Ui_AutoConfigStartPage ui;
	ui.setupUi(&page);
	const auto *stream = page.findChild<QCheckBox *>("streaming");
	const auto *record = page.findChild<QCheckBox *>("recording");
	if (!stream || !record || stream->text() != "I'll stream" || record->text() != "I'll record") {
		qFatal("Expected independent I'll stream and I'll record checkboxes");
	}
}

class UsagePage final : public QWizardPage {
public:
	Ui_AutoConfigStartPage ui;

	explicit UsagePage(bool virtualCamera) { AutoConfigPolicy::setupStartForm(ui, this, virtualCamera); }

	bool isComplete() const override { return AutoConfigPolicy::startUsage(ui).complete(); }
	int nextId() const override { return AutoConfigPolicy::route(AutoConfigPolicy::startUsage(ui)).afterStart; }
};

static void checkUsageFlow(QWizard &wizard, UsagePage &page, bool virtualCamera)
{
	using namespace AutoConfigPolicy;
	auto &ui = page.ui;
	auto check = [&](bool stream, bool record, bool camera, Page afterStart, Page afterVideo) {
		const auto usage = startUsage(ui);
		if (usage.stream != stream || usage.record != record || usage.virtualCamera != camera ||
		    ui.streaming->isEnabled() == camera || ui.recording->isEnabled() == camera) {
			qFatal("Unexpected usage selections");
		}
		if (wizard.button(QWizard::NextButton)->isEnabled() != usage.complete() ||
		    page.nextId() != afterStart || route(usage).afterVideo != afterVideo) {
			qFatal("Unexpected wizard route for stream=%d record=%d virtual camera=%d", stream, record,
			       camera);
		}
	};
	check(true, false, false, VideoPage, StreamPage);
	ui.recording->click();
	check(true, true, false, VideoPage, StreamPage);
	if (virtualCamera) {
		ui.virtualCam->click();
		check(false, false, true, TestPage, TestPage);
		ui.virtualCam->click();
		check(true, true, false, VideoPage, StreamPage);
	}
	ui.streaming->click();
	check(false, true, false, VideoPage, TestPage);
	ui.recording->click();
	check(false, false, false, VideoPage, TestPage);
	if (virtualCamera) {
		ui.virtualCam->click();
		check(false, false, true, TestPage, TestPage);
		ui.virtualCam->click();
		check(false, false, false, VideoPage, TestPage);
	}
	ui.streaming->click();
}

static void checkStartPage(bool virtualCamera)
{
	using namespace AutoConfigPolicy;
	QWizard wizard;
	auto *page = new UsagePage(virtualCamera);
	const auto &ui = page->ui;
	wizard.setPage(StartPage, page);
	wizard.setPage(VideoPage, new QWizardPage);
	wizard.setPage(StreamPage, new QWizardPage);
	wizard.setPage(TestPage, new QWizardPage);
	wizard.show();
	QApplication::processEvents();

	if (page->title() != "How will you use OBS-Studio-Rust?" ||
	    page->subTitle() != "Select streaming, recording, or both.") {
		qFatal("Expected the start page to explain which setup steps come next");
	}
	QStringList labels;
	for (auto *label : page->findChildren<QLabel *>()) {
		if (label->isVisible()) {
			labels << label->text();
		}
	}
	QStringList choices;
	for (auto *button : page->findChildren<QCheckBox *>()) {
		if (button->isVisible()) {
			choices << button->text();
		}
	}
	QStringList expected{"I'll stream", "I'll record"};
	if (virtualCamera) {
		expected << "Virtual camera only";
	}
	if (choices != expected ||
	    !labels.contains(
		    "Choose video settings, then your streaming service. Enter your stream key or connect "
		    "your account. A short, optional bandwidth test helps pick your bitrate and resolution.") ||
	    !labels.contains("We test your encoder and choose high-quality recording settings when possible.") ||
	    labels.contains("No tests. Keeps your canvas resolution at 30 fps.") != virtualCamera) {
		qFatal("Expected each available choice and its setup description");
	}
	if (!labels.contains("These choices don't change buffering or latency.") ||
	    !labels.contains(
		    "We test your encoder for streaming or recording. Only streaming offers an upload bandwidth test.") ||
	    !labels.contains("This can be run at any time by going to the Tools menu.")) {
		qFatal("Missing latency, test scope or Tools information");
	}
	const QString visible = page->title() + page->subTitle() + choices.join(' ') + labels.join(' ');
	if (visible.contains("Optimize", Qt::CaseInsensitive)) {
		qFatal("Setup choices must not promise optimization");
	}

	checkUsageFlow(wizard, *page, virtualCamera);
	const auto checkDescription = [&](const QCheckBox *button, const QLabel *description) {
		if (button->accessibleDescription() != description->text() ||
		    ui.verticalLayout->indexOf(description) != ui.verticalLayout->indexOf(button) + 1) {
			qFatal("Description missing or misplaced for %s", qPrintable(button->text()));
		}
	};
	checkDescription(ui.streaming, ui.streamingDescription);
	checkDescription(ui.recording, ui.recordingDescription);
	if (virtualCamera) {
		checkDescription(ui.virtualCam, ui.virtualCamDescription);
	}
	for (auto *label : page->findChildren<QLabel *>()) {
		if (label->isVisible() && (!page->rect().contains(label->geometry()) ||
					   label->height() < label->heightForWidth(label->width()))) {
			qFatal("Clipped wizard text in %s", qPrintable(label->objectName()));
		}
	}

	auto *notice = page->findChild<QLabel *>("forkNotice");
	if (!notice || !notice->isVisible()) {
		qFatal("Missing fork notice on the wizard start page");
	}
	if (!notice->wordWrap() || !notice->openExternalLinks() ||
	    !(notice->textInteractionFlags() & Qt::LinksAccessibleByMouse)) {
		qFatal("Expected a wrapped notice with clickable external links");
	}

	QTextDocument document;
	document.setHtml(notice->text());
	const QString text = document.toPlainText();
	if (!text.contains("Independent protest fork, not upstream OBS Studio.") ||
	    !text.contains("OBS-Studio-Rust is an independent protest fork of OBS Studio, rebuilt in Rust with "
			   "long-standing upstream bugs finally fixed.") ||
	    !text.contains("It is not affiliated with, endorsed by, or maintained by the OBS Project.") ||
	    !text.contains("Report bugs and get help at github.com/obs-rust/obs-studio.")) {
		qFatal("Missing fork or support information");
	}
	const auto link = document.find("github.com/obs-rust/obs-studio");
	if (link.charFormat().anchorHref() != "https://github.com/obs-rust/obs-studio/issues") {
		qFatal("Missing link to the fork issue tracker");
	}
	for (auto *choice : page->findChildren<QCheckBox *>()) {
		if (!choice->isVisible()) {
			continue;
		}
		if (!page->rect().contains(choice->geometry()) || notice->geometry().intersects(choice->geometry())) {
			qFatal("Wizard choice obscured by the notice");
		}
	}
}

static void checkStages()
{
	using namespace AutoConfigPolicy;
	constexpr Usage stream{true, false};
	constexpr Usage record{false, true};
	constexpr Usage both{true, true};
	constexpr Usage camera{false, false, true};
	for (bool bandwidth : {false, true}) {
		const auto firstStream = bandwidth ? Stage::BandwidthTest : Stage::StreamEncoder;
		if (nextStage(Stage::Starting, stream, bandwidth) != firstStream ||
		    nextStage(Stage::Starting, both, bandwidth) != firstStream ||
		    nextStage(Stage::BandwidthTest, both, bandwidth) != Stage::StreamEncoder ||
		    nextStage(Stage::StreamEncoder, stream, bandwidth) != Stage::Finished ||
		    nextStage(Stage::StreamEncoder, both, bandwidth) != Stage::RecordingEncoder ||
		    nextStage(Stage::Starting, record, bandwidth) != Stage::RecordingEncoder ||
		    nextStage(Stage::RecordingEncoder, both, bandwidth) != Stage::Finished ||
		    nextStage(Stage::Starting, camera, bandwidth) != Stage::Finished) {
			qFatal("Incorrect wizard test stages, bandwidth=%d", bandwidth);
		}
	}
}

struct EncoderCase {
	using Hardware = AutoConfigPolicy::Hardware;
	using Encoder = AutoConfigPolicy::Encoder;
	Hardware hardware;
	Encoder stream;
	Encoder recordOnly;
	Encoder together;
	Encoder togetherWithSoftwareStream;
};

static void checkEncoderCase(const EncoderCase &example)
{
	using namespace AutoConfigPolicy;
	constexpr Usage stream{true, false};
	constexpr Usage record{false, true};
	constexpr Usage both{true, true};
	if (streamEncoder(example.hardware, false, false) != Encoder::x264 ||
	    streamEncoder(example.hardware, true, false) != example.stream) {
		qFatal("Incorrect stream encoder for hardware headed by %d", int(example.recordOnly));
	}
	for (auto usage : {stream, record, both}) {
		for (bool probe : {false, true}) {
			for (bool preferHardware : {false, true}) {
				const auto selected = streamEncoder(example.hardware, preferHardware, false);
				const auto actual = recordingPlan(usage, example.hardware, selected, probe);
				const auto separate = preferHardware ? example.together
								     : example.togetherWithSoftwareStream;
				const bool failed = usage.stream && usage.record && separate != Encoder::Stream &&
						    !probe;
				const auto expected = !usage.record   ? Encoder::Stream
						      : !usage.stream ? example.recordOnly
						      : failed        ? Encoder::Stream
								      : separate;
				const auto quality = expected == Encoder::Stream ? Quality::Stream : Quality::High;
				if (actual.encoder != expected || actual.quality != quality ||
				    actual.probeFailed != failed) {
					qFatal("Incorrect recording decision for hardware %d, stream=%d record=%d probe=%d",
					       int(example.recordOnly), usage.stream, usage.record, probe);
				}
			}
		}
	}
}

static void checkEncoderSelection()
{
	using namespace AutoConfigPolicy;
	using E = Encoder;
	const EncoderCase cases[] = {
		{{}, E::x264, E::x264, E::Stream, E::Stream},
		{{true}, E::NVENC, E::NVENC, E::NVENC, E::NVENC},
		{{false, true}, E::QSV, E::QSV, E::QSV, E::QSV},
		{{false, false, true}, E::Apple, E::Apple, E::Apple, E::Apple},
		{{false, false, false, true}, E::AMD, E::AMD, E::AMD, E::AMD},
		{{false, false, false, false, true}, E::x264, E::VAAPI, E::VAAPI, E::VAAPI},
		{{true, true}, E::NVENC, E::NVENC, E::QSV, E::NVENC},
		{{true, false, true}, E::NVENC, E::NVENC, E::Apple, E::NVENC},
		{{true, false, false, true}, E::NVENC, E::NVENC, E::AMD, E::NVENC},
		{{true, false, false, false, true}, E::NVENC, E::NVENC, E::VAAPI, E::NVENC},
		{{false, true, true}, E::QSV, E::QSV, E::Apple, E::QSV},
		{{false, true, false, true}, E::QSV, E::QSV, E::AMD, E::QSV},
		{{false, true, false, false, true}, E::QSV, E::QSV, E::VAAPI, E::QSV},
		{{false, false, true, true}, E::Apple, E::Apple, E::AMD, E::Apple},
		{{false, false, true, false, true}, E::Apple, E::Apple, E::VAAPI, E::Apple},
		{{false, false, false, true, true}, E::AMD, E::AMD, E::VAAPI, E::AMD},
	};
	for (const auto &example : cases) {
		checkEncoderCase(example);
	}
	if (streamEncoder({false, true}, true, true) != E::x264) {
		qFatal("QSV streaming fallback must keep x264 on the affected platform");
	}
}

static void checkSavePolicy()
{
	using namespace AutoConfigPolicy;
	constexpr Usage usages[] = {{true, false}, {false, true}, {true, true}, {false, false, true}};
	for (auto mode : {OutputMode::Simple, OutputMode::Advanced, OutputMode::Unset}) {
		for (auto usage : usages) {
			for (bool optIn : {false, true}) {
				for (auto encoder : {Encoder::x264, Encoder::Stream}) {
					for (bool replaceFps : {false, true}) {
						const auto plan = savePlan(usage, mode, optIn, {encoder}, replaceFps);
						const bool keepAdvanced = mode == OutputMode::Advanced && !optIn;
						if (plan.writeSimpleMode != (!usage.virtualCamera && !keepAdvanced) ||
						    changesOutputMode(mode, optIn) !=
							    (mode != OutputMode::Simple && !keepAdvanced) ||
						    plan.stream != usage.stream ||
						    plan.recordingQuality != usage.record ||
						    plan.recordingEncoder !=
							    (usage.record && encoder != Encoder::Stream) ||
						    plan.fps != (replaceFps || usage.virtualCamera)) {
							qFatal("Unexpected save plan for mode=%d stream=%d record=%d",
							       int(mode), usage.stream, usage.record);
						}
					}
				}
			}
		}
	}
}

static void checkProbeNotice(bool succeeded)
{
	using namespace AutoConfigPolicy;
	QWidget page;
	QFormLayout form(&page);
	const auto plan = recordingPlan({true, true}, {false, true}, Encoder::QSV, succeeded);
	AutoConfigResultsForm::showRecordingProbeResult(form, plan);
	const auto *notice = page.findChild<QLabel *>();
	if (succeeded) {
		if (notice) {
			qFatal("Successful probe showed a sharing warning");
		}
	} else if (!notice || !notice->wordWrap() ||
		   notice->text() !=
			   "Your encoder can't run two sessions at once, so recording uses the stream encoder.") {
		qFatal("Failed concurrent encoder probe did not explain sharing");
	}
}

static void checkResultsPage(AutoConfigPolicy::OutputMode mode, bool optIn, bool accept)
{
	using namespace AutoConfigPolicy;
	QTemporaryDir path;
	if (!path.isValid()) {
		qFatal("Could not create a temporary profile");
	}
	const auto fileName = path.filePath("basic.ini");
	QSettings profile(fileName, QSettings::IniFormat);
	const QString current = mode == OutputMode::Advanced ? "Advanced"
				: mode == OutputMode::Simple ? "Simple"
							     : "Not set";
	if (mode != OutputMode::Unset) {
		profile.setValue("Output/Mode", current);
	}
	profile.sync();

	QWizard wizard;
	auto *page = new QWizardPage;
	Ui_AutoConfigTestPage ui;
	ui.setupUi(page);
	auto *form = new QFormLayout;
	ui.finishPageLayout->insertLayout(3, form);
	ui.stackedWidget->setCurrentWidget(ui.finishPage);
	AutoConfigResultsForm::showOutputMode(ui, *form, mode, current);
	QObject::connect(&wizard, &QDialog::accepted, [&] {
		const auto plan = savePlan({false, true}, mode, ui.switchOutputMode->isChecked(),
					   {Encoder::x264, Quality::High}, true);
		applyOutputMode(plan, [&](const char *value) { profile.setValue("Output/Mode", value); });
		profile.sync();
	});
	wizard.addPage(page);
	wizard.show();
	QApplication::processEvents();

	const bool advanced = mode == OutputMode::Advanced;
	if (ui.switchOutputMode->isVisible() != advanced || ui.advancedOutputNotice->isVisible() != advanced ||
	    ui.switchOutputMode->isChecked()) {
		qFatal("Expected the opt-in and notice only for Advanced, with opt-in unchecked");
	}
	if (advanced &&
	    (ui.switchOutputMode->text() != "Switch Output Mode from Advanced to Simple so these results take effect" ||
	     ui.advancedOutputNotice->text() !=
		     "Encoder, video bitrate, and recording quality changes apply only in "
		     "Simple mode. Video and any stream service changes apply in either mode." ||
	     !ui.advancedOutputNotice->wordWrap())) {
		qFatal("Missing Advanced output warning");
	}

	const auto modeRowVisible = [&] {
		const auto labels = ui.finishPage->findChildren<QLabel *>();
		for (const auto *label : labels) {
			if (label->isVisible() && label->text() == current + QStringLiteral(" → Simple")) {
				return true;
			}
		}
		return false;
	};
	if (modeRowVisible() != (mode == OutputMode::Unset)) {
		qFatal("Unexpected output-mode row before opt-in");
	}
	if (optIn) {
		ui.switchOutputMode->click();
		if (!modeRowVisible()) {
			qFatal("Opt-in should show Advanced → Simple");
		}
		ui.switchOutputMode->click();
		if (modeRowVisible()) {
			qFatal("Clearing opt-in should hide the output-mode row");
		}
		ui.switchOutputMode->click();
	}

	wizard.button(accept ? QWizard::FinishButton : QWizard::CancelButton)->click();
	const QSettings saved(fileName, QSettings::IniFormat);
	const auto savedMode = saved.value("Output/Mode").toString();
	const auto expectedMode = accept && (!advanced || optIn) ? QString("Simple") : current;
	if ((wizard.result() == QDialog::Accepted) != accept || savedMode != expectedMode) {
		qFatal("Expected saved output mode %s, got %s", qPrintable(expectedMode), qPrintable(savedMode));
	}
}

static void checkLatencySettings()
{
	using namespace AutoConfigPolicy;
	for (auto usage : {Usage{true, false}, Usage{true, true}, Usage{false, true}, Usage{false, false, true}}) {
		for (auto mode : {OutputMode::Simple, OutputMode::Advanced, OutputMode::Unset}) {
			for (bool optIn : {false, true}) {
				for (bool low : {false, true}) {
					QTemporaryDir directory;
					const auto profileFile = directory.filePath("basic.ini");
					const auto userFile = directory.filePath("user.ini");
					QSettings profile(profileFile, QSettings::IniFormat);
					QSettings user(userFile, QSettings::IniFormat);
					profile.setValue("Output/DelayEnable", true);
					int writes = 0;
					applyLatency(savePlan(usage, mode, optIn, {}, false), low,
						     [&](LatencyScope scope, const char *section, const char *key,
							 const char *, bool value) {
							     auto &settings = scope == LatencyScope::Profile ? profile
													     : user;
							     settings.setValue(
								     QStringLiteral("%1/%2").arg(section, key), value);
							     writes++;
						     });
					const bool applies = low && usage.stream &&
							     (mode != OutputMode::Advanced || optIn);
					if (writes != (applies ? 3 : 0)) {
						qFatal("Expected %d latency key writes, got %d", applies ? 3 : 0,
						       writes);
					}
					const QStringList expectedProfile =
						applies ? QStringList{"Output/DelayEnable",
								      "SimpleOutput/StreamLowLatency"}
							: QStringList{"Output/DelayEnable"};
					const QStringList expectedUser =
						applies ? QStringList{"Audio/LowLatencyAudioBuffering"} : QStringList{};
					if (profile.allKeys() != expectedProfile || user.allKeys() != expectedUser ||
					    profile.value("Output/DelayEnable").toBool() == applies ||
					    profile.value("SimpleOutput/StreamLowLatency").toBool() != applies ||
					    user.value("Audio/LowLatencyAudioBuffering").toBool() != applies) {
						qFatal("Unexpected latency settings in the temporary profile or user configuration");
					}
				}
			}
		}
	}
}

static void checkLatencyPreview(AutoConfigPolicy::OutputMode mode, bool low)
{
	using namespace AutoConfigPolicy;
	QWizardPage page;
	Ui_AutoConfigTestPage ui;
	ui.setupUi(&page);
	ui.stackedWidget->setCurrentWidget(ui.finishPage);
	auto *form = new QFormLayout;
	ui.finishPageLayout->insertLayout(3, form);
	const bool advanced = mode == OutputMode::Advanced;
	AutoConfigResultsForm::showLatencyChanges(ui, *form, savePlan({true, false}, mode, true, {}, false), low,
						  advanced, [](LatencyScope, const char *section, const char *) {
							  return QLatin1StringView(section) == "Output";
						  });
	if (form->rowCount() != (low ? 3 : 0)) {
		qFatal("Expected only the latency settings that will change in the results");
	}
	for (int row = 0; row < form->rowCount(); row++) {
		if (form->isRowVisible(row) == advanced) {
			qFatal("Latency changes should stay hidden until Simple mode is selected");
		}
	}
	if (advanced && low) {
		ui.switchOutputMode->setChecked(true);
		for (int row = 0; row < form->rowCount(); row++) {
			if (!form->isRowVisible(row)) {
				qFatal("Selecting Simple mode should show the latency changes");
			}
		}
	}
}

static void checkLatencyWidgets()
{
	QWizardPage video;
	Ui_AutoConfigVideoPage videoUi;
	videoUi.setupUi(&video);
	const auto *standard = video.findChild<QRadioButton *>("standardLatency");
	auto *low = video.findChild<QRadioButton *>("lowLatency");
	if (!standard || !low || !standard->isChecked() || low->isChecked() ||
	    standard->text() != "Standard (recommended)" || low->text() != "Low latency (interactive streams)") {
		qFatal("Expected a Standard default and a Low latency option on the streaming route");
	}
	low->click();
	if (!low->isChecked() || standard->isChecked()) {
		qFatal("Expected Low latency to replace the Standard selection");
	}

	QWizardPage results;
	Ui_AutoConfigTestPage resultsUi;
	resultsUi.setupUi(&results);
	const auto *link = results.findChild<QLabel *>("latencyHelp");
	if (!QFile::exists(QStringLiteral(LATENCY_HELP_FILE)) || !link || !link->openExternalLinks() ||
	    !link->text().contains(
		    "https://github.com/obs-rust/obs-studio/blob/master/docs/latency-and-buffering.md") ||
	    !link->text().contains("What affects latency?")) {
		qFatal("Expected the results to link to the latency and buffering help page");
	}
}

int main(int argc, char **argv)
{
	CheckForeignDisplay();
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);
	EnglishLocale locale;
	app.installTranslator(&locale);
	checkUsageCheckboxes();
	checkStartPage(false);
	checkStartPage(true);
	using AutoConfigPolicy::OutputMode;
	checkStages();
	checkEncoderSelection();
	checkSavePolicy();
	checkLatencySettings();
	checkLatencyWidgets();
	checkLatencyPreview(OutputMode::Simple, true);
	checkLatencyPreview(OutputMode::Simple, false);
	checkLatencyPreview(OutputMode::Advanced, true);
	checkProbeNotice(true);
	checkProbeNotice(false);
	checkResultsPage(OutputMode::Advanced, false, true);
	checkResultsPage(OutputMode::Advanced, true, true);
	checkResultsPage(OutputMode::Advanced, true, false);
	checkResultsPage(OutputMode::Simple, false, true);
	checkResultsPage(OutputMode::Unset, false, true);
	return 0;
}
