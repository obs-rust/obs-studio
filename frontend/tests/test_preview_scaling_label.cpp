/* The preview's fixed zoom is sized in device pixels, and its labels say so
 * (obs-rust/obs-studio#7801).
 *
 * At a fixed zoom the preview draws the canvas at zoom x canvas size in the
 * screen's own (device) pixels, so that 100% puts one canvas pixel on one
 * screen pixel. On a monitor with display scaling the same preview is then
 * smaller in logical pixels, while the scaling box showed an unqualified
 * "Scaled (960x540)" and the percentage label only "50%". The box now names
 * the unit, and both widgets explain the percentage in a tooltip.
 *
 * Builds the real OBSPreviewScalingComboBox and OBSPreviewScalingLabel on
 * Qt's offscreen platform with the strings of the real en-US.ini. Display
 * scaling is fixed when QApplication starts, so the test runs itself again
 * once per scale factor (QT_SCALE_FACTOR 1, 1.5, 1.75, 1.95): the numbers
 * must be the same at every one. */
#include "frontend/components/OBSPreviewScalingComboBox.cpp.hpp"
#include "frontend/components/OBSPreviewScalingLabel.cpp.hpp"

#include <QApplication>
#include <QProcess>
#include <QSettings>

#include <cstdio>
#include <cstring>

static int failures;

static void check(bool condition, const char *what, const QString &got = QString())
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s (got \"%s\")\n", what, got.toUtf8().constData());
		failures++;
	}
}

QString QTStr(const char *lookupVal)
{
	static QSettings strings{FRONTEND_LOCALE, QSettings::IniFormat};
	return strings.value(lookupVal, QString::fromUtf8(lookupVal)).toString();
}

/* The preview scaling box as OBSBasic sets it up (forms/OBSBasic.ui and
 * OBSBasic::OBSBasic): Scale to Window and Canvas, a 1920x1080 canvas and
 * the same output size, so there is no Output entry. */
struct ScalingControls {
	OBSPreviewScalingComboBox box;
	OBSPreviewScalingLabel percent;

	ScalingControls()
	{
		box.addItem(QTStr("Basic.MainMenu.Edit.Scale.Window"));
		box.addItem(QTStr("Basic.MainMenu.Edit.Scale.Canvas"));
		box.CanvasResized(1920, 1080);
		box.OutputResized(1920, 1080);
		box.show();
		percent.show();
	}

	void fixed_zoom(float scale)
	{
		box.PreviewFixedScalingChanged(true);
		box.PreviewScaleChanged(scale);
		percent.PreviewScaleChanged(scale);
	}
};

static void test_widgets_see_the_scale_factor(double factor)
{
	ScalingControls controls;
	check(qFuzzyCompare(controls.box.devicePixelRatioF(), factor), "the box runs at the requested scale factor",
	      QString::number(controls.box.devicePixelRatioF()));
}

static void test_half_zoom_names_device_pixels()
{
	ScalingControls controls;
	controls.fixed_zoom(0.5f);

	check(controls.box.currentIndex() == -1, "50% is no preset entry",
	      QString::number(controls.box.currentIndex()));
	QString shown = controls.box.placeholderText();
	check(shown.contains("960x540"), "50% of a 1920x1080 canvas is 960x540", shown);
	check(shown.contains("device pixels"), "the 50% size names its unit", shown);
	check(controls.percent.text() == "50%", "the zoom label shows 50%", controls.percent.text());
}

static void test_full_zoom_is_the_canvas()
{
	ScalingControls controls;
	controls.fixed_zoom(1.0f);

	check(controls.box.currentIndex() == 1, "100% selects the Canvas entry",
	      QString::number(controls.box.currentIndex()));
	check(controls.box.currentText().contains("1920x1080"), "the Canvas entry shows 1920x1080",
	      controls.box.currentText());
	check(controls.percent.text() == "100%", "the zoom label shows 100%", controls.percent.text());
}

static void test_tooltips_explain_the_percentage()
{
	ScalingControls controls;
	controls.fixed_zoom(0.5f);

	for (QWidget *widget : {static_cast<QWidget *>(&controls.box), static_cast<QWidget *>(&controls.percent)}) {
		QString tip = widget->toolTip();
		check(tip.contains("canvas pixel"), "the tooltip relates the zoom to canvas pixels", tip);
		check(tip.contains("device pixel"), "the tooltip relates the zoom to device pixels", tip);
	}
}

static int run_at_scale_factor(int argc, char **argv, double factor)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	test_widgets_see_the_scale_factor(factor);
	test_half_zoom_names_device_pixels();
	test_full_zoom_is_the_canvas();
	test_tooltips_explain_the_percentage();

	if (failures) {
		std::fprintf(stderr, "%d check(s) failed at scale factor %s\n", failures,
			     QString::number(factor).toUtf8().constData());
		return 1;
	}
	std::printf("preview scaling labels pass at scale factor %s\n", QString::number(factor).toUtf8().constData());
	return 0;
}

int main(int argc, char **argv)
{
	if (argc == 3 && std::strcmp(argv[1], "--scale-factor") == 0) {
		return run_at_scale_factor(argc, argv, QString::fromUtf8(argv[2]).toDouble());
	}

	int failed = 0;
	for (const char *factor : {"1", "1.5", "1.75", "1.95"}) {
		QProcess child;
		QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
		env.insert("QT_SCALE_FACTOR", factor);
		env.insert("QT_QPA_PLATFORM", "offscreen");
		env.remove("QT_AUTO_SCREEN_SCALE_FACTOR");
		env.remove("QT_SCREEN_SCALE_FACTORS");
		child.setProcessEnvironment(env);
		child.setProcessChannelMode(QProcess::ForwardedChannels);
		child.start(QString::fromLocal8Bit(argv[0]), {"--scale-factor", factor});
		if (!child.waitForFinished(60000) || child.exitStatus() != QProcess::NormalExit ||
		    child.exitCode() != 0) {
			std::fprintf(stderr, "FAIL: run at scale factor %s\n", factor);
			failed++;
		}
	}

	if (failed) {
		std::fprintf(stderr, "%d scale factor run(s) failed\n", failed);
		return 1;
	}
	std::printf("all preview scaling label checks passed\n");
	return 0;
}
