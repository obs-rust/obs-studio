// Exercise the same generated form on first launch and when Tools opens a fresh wizard.
#include "ui_AutoConfigStartPage.h"

#include <QApplication>
#include <QSettings>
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
	ui.setupUi(page);
	if (virtualCamera) {
		ui.verticalLayout->insertWidget(2, new QRadioButton("Virtual camera", page));
	}
	wizard.addPage(page);
	wizard.show();
	QApplication::processEvents();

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
		if (!choice->isVisible() || !page->rect().contains(choice->geometry()) ||
		    notice->geometry().intersects(choice->geometry())) {
			qFatal("Wizard choice obscured by the notice");
		}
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
	return 0;
}
