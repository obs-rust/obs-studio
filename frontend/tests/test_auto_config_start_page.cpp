// Exercise the same generated form on first launch and when Tools opens a fresh wizard.
#include "../wizards/AutoConfigStartForm.hpp"
#include "../wizards/AutoConfigResultsForm.hpp"

#include <QApplication>
#include <QCheckBox>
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

static void checkStartPage(bool virtualCamera)
{
	QWizard wizard;
	auto *page = new QWizardPage;
	Ui_AutoConfigStartPage ui;
	using namespace AutoConfigPolicy;
	Type selected = Type::Streaming;
	setupStartForm(ui, page, virtualCamera, [&](Type type) { selected = type; });
	wizard.addPage(page);
	wizard.show();
	QApplication::processEvents();

	if (page->title() != "How will you use OBS-Studio-Rust?" ||
	    page->subTitle() != "Your choice determines which setup steps come next.") {
		qFatal("Expected the start page to explain which setup steps come next");
	}
	QStringList labels;
	for (auto *label : page->findChildren<QLabel *>()) {
		if (label->isVisible()) {
			labels << label->text();
		}
	}
	QStringList choices;
	for (auto *button : page->findChildren<QRadioButton *>()) {
		if (button->isVisible()) {
			choices << button->text();
		}
	}
	QStringList expected{"Streaming (and recording)", "Recording only"};
	if (virtualCamera) {
		expected << "Virtual camera only";
	}
	if (choices != expected ||
	    !labels.contains(
		    "Choose video settings, then your streaming service. Enter your stream key or connect "
		    "your account. A short, optional bandwidth test helps pick your bitrate and resolution.") ||
	    !labels.contains("No stream key needed. We test your encoder and pick a high-quality recording setup.") ||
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

	if (!ui.streaming->isChecked()) {
		qFatal("Expected streaming by default");
	}
	auto checkChoice = [&](QRadioButton *button, QLabel *description, Type type, const char *key, Page first,
			       Page second) {
		button->click();
		const auto path = route(selected);
		if (!button->isChecked() || selected != type || QString(path.description) != key ||
		    path.afterStart != first || path.afterVideo != second) {
			qFatal("Wrong setup path for %s", key);
		}
		if (description->text() != QCoreApplication::translate("AutoConfigStartPage", key) ||
		    button->accessibleDescription() != description->text() ||
		    ui.verticalLayout->indexOf(description) != ui.verticalLayout->indexOf(button) + 1) {
			qFatal("Wrong description for %s", key);
		}
	};
	checkChoice(ui.recording, ui.recordingDescription, Type::Recording,
		    "Basic.AutoConfig.StartPage.Recording.Description", VideoPage, TestPage);
	checkChoice(ui.streaming, ui.streamingDescription, Type::Streaming,
		    "Basic.AutoConfig.StartPage.Streaming.Description", VideoPage, StreamPage);
	if (virtualCamera) {
		checkChoice(ui.virtualCam, ui.virtualCamDescription, Type::VirtualCam,
			    "Basic.AutoConfig.StartPage.VirtualCam.Description", TestPage, TestPage);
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
	for (auto *choice : page->findChildren<QRadioButton *>()) {
		if (!choice->isVisible()) {
			continue;
		}
		if (!page->rect().contains(choice->geometry()) || notice->geometry().intersects(choice->geometry())) {
			qFatal("Wizard choice obscured by the notice");
		}
	}
}

static void checkSavePolicy()
{
	using namespace AutoConfigPolicy;
	for (auto mode : {OutputMode::Simple, OutputMode::Advanced, OutputMode::Unset}) {
		for (auto type : {Type::Streaming, Type::Recording, Type::VirtualCam}) {
			for (bool optIn : {false, true}) {
				for (bool separateRecordingEncoder : {false, true}) {
					for (bool replaceFps : {false, true}) {
						const auto plan = savePlan(type, mode, optIn, separateRecordingEncoder,
									   replaceFps);
						const bool keepAdvanced = mode == OutputMode::Advanced && !optIn;
						if (plan.writeSimpleMode != !keepAdvanced ||
						    changesOutputMode(mode, optIn) !=
							    (mode != OutputMode::Simple && !keepAdvanced) ||
						    plan.stream != (type == Type::Streaming) ||
						    plan.recordingEncoder != separateRecordingEncoder ||
						    plan.fps != replaceFps) {
							qFatal("Unexpected save plan for mode %d, usage %d, opt-in %d",
							       int(mode), int(type), optIn);
						}
					}
				}
			}
		}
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
		const auto plan = savePlan(Type::Recording, mode, ui.switchOutputMode->isChecked(), true, true);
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

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);
	EnglishLocale locale;
	app.installTranslator(&locale);
	checkUsageCheckboxes();
	checkStartPage(false);
	checkStartPage(true);
	using AutoConfigPolicy::OutputMode;
	checkSavePolicy();
	checkResultsPage(OutputMode::Advanced, false, true);
	checkResultsPage(OutputMode::Advanced, true, true);
	checkResultsPage(OutputMode::Advanced, true, false);
	checkResultsPage(OutputMode::Simple, false, true);
	checkResultsPage(OutputMode::Unset, false, true);
	return 0;
}
