/* Without a Virtual Camera output the button explains what is missing instead
 * of disappearing (obs-rust/obs-studio#8466).
 *
 * The real OBSBasicControls, its real form and the real English text. */
#include "frontend/build/frontend-widgets.pch.hpp"

#include <QApplication>
#include <QPushButton>
#include <QSettings>
#include <QTimer>
#include <QTranslator>

#include <cstdio>

class EnglishLocale final : public QTranslator {
	QSettings strings{FRONTEND_LOCALE, QSettings::IniFormat};

public:
	bool isEmpty() const override { return false; }
	QString translate(const char *, const char *key, const char *, int) const override
	{
		return strings.value(key).toString();
	}
};

static int failures;

static void check(bool ok, const char *what)
{
	if (!ok) {
		std::fprintf(stderr, "FAILED: %s\n", what);
		failures++;
	}
}

struct Window {
	OBSBasic main;
	OBSBasicControls controls{&main};
	QPushButton *button = controls.findChild<QPushButton *>("virtualCamButton");
	QPushButton *config = controls.findChild<QPushButton *>("virtualCamConfigButton");
	int starts = 0;

	Window()
	{
		QObject::connect(&controls, &OBSBasicControls::VirtualCamButtonClicked, &controls,
				 [this]() { starts++; });
	}

	/* Clicks the button and returns the text of the dialog it opens, if any. */
	QString click()
	{
		QString text;
		QTimer::singleShot(0, &controls, [&text]() {
			if (auto box = qobject_cast<QMessageBox *>(QApplication::activeModalWidget())) {
				check(!box->windowTitle().isEmpty(), "the dialog has a title");
				check(box->textFormat() == Qt::RichText, "the dialog shows rich text");
				check(box->textInteractionFlags().testFlag(Qt::TextSelectableByMouse),
				      "the commands can be copied");
				check(box->textInteractionFlags().testFlag(Qt::LinksAccessibleByMouse),
				      "the link can be clicked");
				text = box->text();
				box->accept();
			}
		});
		button->click();
		QCoreApplication::processEvents();
		return text;
	}
};

static void hidden_without_a_hint()
{
	Window window;
	check(window.button->isHidden(), "the button is hidden by default");
	emit window.main.VirtualCamUnavailable({});
	check(window.button->isHidden(), "an empty hint keeps the button hidden");
	check(window.config->isHidden(), "an empty hint keeps the settings button hidden");
}

static void a_missing_camera_is_explained()
{
	Window window;
	emit window.main.VirtualCamUnavailable({"Basic.VCam.Unavailable.Linux", "https://example.com/camera"});
	check(!window.button->isHidden(), "the button is visible when the camera is missing");
	check(window.config->isHidden(), "there is nothing to configure");

	for (int i = 0; i < 2; i++) {
		const QString text = window.click();
		for (const char *part : {"v4l2loopback-dkms", "linux-headers-amd64", "akmod-v4l2loopback", "pacman", "Secure Boot", "Flatpak",
					 "restart OBS", "https://example.com/camera"}) {
			check(text.contains(part), part);
		}
		check(!text.contains("%1"), "the link is filled in");
	}
	check(window.starts == 0, "a click does not start the camera");
}

static void a_working_camera_starts()
{
	Window window;
	emit window.main.VirtualCamEnabled();
	check(!window.button->isHidden() && !window.config->isHidden(), "both buttons are visible");
	check(window.click().isEmpty(), "no explanation for a working camera");
	check(window.starts == 1, "a click starts the camera");
}

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);
	EnglishLocale locale;
	app.installTranslator(&locale);

	hidden_without_a_hint();
	a_missing_camera_is_explained();
	a_working_camera_starts();

	if (failures) {
		std::fprintf(stderr, "test_vcam_unavailable: %d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_vcam_unavailable: ok");
	return 0;
}
