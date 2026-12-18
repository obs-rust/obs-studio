// Exercise the same generated form on first launch and when Tools opens a fresh wizard.
#include "../wizards/AutoConfigStartForm.hpp"

#include <QApplication>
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

static void checkAcceptKeepsAdvanced()
{
	QTemporaryDir path;
	if (!path.isValid()) {
		qFatal("Could not create a temporary profile");
	}
	QSettings profile(path.filePath("basic.ini"), QSettings::IniFormat);
	profile.setValue("Output/Mode", "Advanced");
	QWizard wizard;
	wizard.addPage(new QWizardPage);
	QObject::connect(&wizard, &QDialog::accepted, [&] {
		const auto current = profile.value("Output/Mode").toByteArray();
		AutoConfigPolicy::applyOutputMode(current.constData(), false,
						  [&](const char *mode) { profile.setValue("Output/Mode", mode); });
		profile.sync();
	});
	wizard.show();
	wizard.button(QWizard::FinishButton)->click();
	const auto mode = profile.value("Output/Mode").toString();
	if (wizard.result() != QDialog::Accepted || mode != "Advanced") {
		qFatal("Accept without opt-in must keep Advanced output mode, got %s", qPrintable(mode));
	}
}

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);
	EnglishLocale locale;
	app.installTranslator(&locale);
	checkStartPage(false);
	checkStartPage(true);
	checkAcceptKeepsAdvanced();
	return 0;
}
