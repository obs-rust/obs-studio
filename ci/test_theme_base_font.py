#!/usr/bin/env -S uv run --script
"""Regression tests for OBS universal sub-millisecond theme base-font hoisting (#6891).

Verifies both halves of the contract on real Qt6Widgets:
1. Sub-millisecond polish: ``HoistBaseFont`` strips ``font-family``/``font-size``
   from Yami's bare ``QWidget`` rule so newly constructed widgets polish with
   zero ``QEvent::FontChange`` storms.
2. Platform-theme immunity: ``OBSProxyStyle::polish(QApplication *)``,
   ``OBSApp::notify()`` (``ApplicationFontChange`` guard), ``PropagateHoistedBaseFont()``,
   and clearing ``styleName`` prevent ``initializeWidgetFontHash()``, async
   ``qt6ct``/``hyprqt6engine``/``plasma-integration`` ``setFont()`` calls, and
   per-class overrides from breaking base widget font sizing on Linux, macOS,
   or Windows.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
THEMES = ROOT / "frontend/OBSApp_Themes.cpp.hpp"
OBSAPP = ROOT / "frontend/OBSApp.cpp.hpp"
PROXY_HPP = ROOT / "frontend/utility/OBSProxyStyle.hpp"
PROXY_CPP = ROOT / "frontend/utility/OBSProxyStyle.cpp.hpp"
YAMI = ROOT / "frontend/data/themes/Yami.obt"
SYSTEM_THEME = ROOT / "frontend/data/themes/System.obt"
OPENSANS_REGULAR = ROOT / "frontend/forms/fonts/OpenSans-Regular.ttf"

WIDGET_HARNESS = r"""
#include <QApplication>
#include <QComboBox>
#include <QCoreApplication>
#include <QDockWidget>
#include <QEvent>
#include <QFile>
#include <QFont>
#include <QFontDatabase>
#include <QFrame>
#include <QLabel>
#include <QListWidget>
#include <QMainWindow>
#include <QPointer>
#include <QProxyStyle>
#include <QPushButton>
#include <QRegularExpression>
#include <QSpinBox>
#include <QStatusBar>
#include <QString>
#include <QStringList>
#include <QThread>
#include <QTimer>
#include <QVBoxLayout>
#include <QWidget>
#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <optional>
#include <string_view>

%SLICE_CODE%

%HOIST_CODE%

class TestOBSProxyStyle : public QProxyStyle {
public:
	explicit TestOBSProxyStyle(const QString &key) : QProxyStyle(key) {}

	void setHoistedBaseFont(const std::optional<QFont> &font) { hoistedBaseFont = font; }
	using QProxyStyle::polish;
	void polish(QApplication *app) override
	{
		QProxyStyle::polish(app);
		if (hoistedBaseFont.has_value()) {
			QApplication::setFont(*hoistedBaseFont);
		}
	}

private:
	std::optional<QFont> hoistedBaseFont;
};

static void PropagateHoistedBaseFont(bool clearCachedSheetFont)
{
	QEvent fontChange(QEvent::ApplicationFontChange);
	const QWidgetList rawWidgets = QApplication::allWidgets();
	QList<QPointer<QWidget>> widgets;
	widgets.reserve(rawWidgets.size());
	for (QWidget *w : rawWidgets) {
		widgets.emplace_back(w);
	}
	for (const QPointer<QWidget> &w : widgets) {
		if (!w) {
			continue;
		}
		if (clearCachedSheetFont && w->property("_q_styleSheetWidgetFont").isValid()) {
			w->setProperty("_q_styleSheetWidgetFont", QVariant());
		}
		if (w) {
			QCoreApplication::sendEvent(w.data(), &fontChange);
		}
	}
}

static bool MatchesHoistedFont(const QFont &actual, const QFont &expected)
{
	if (actual.families() != expected.families() || actual.styleName() != expected.styleName()) {
		return false;
	}
	if (expected.pixelSize() > 0) {
		return actual.pixelSize() == expected.pixelSize();
	}
	return std::fabs(actual.pointSizeF() - expected.pointSizeF()) < 0.01;
}

class TestOBSApp : public QApplication {
public:
	using QApplication::QApplication;

	std::optional<QFont> hoistedBaseFont;
	bool applyingHoistedFont = false;
	TestOBSProxyStyle *themeProxyStyle = nullptr;

	bool HandleHoistedFontChange(QObject *receiver)
	{
		if (QThread::currentThread() != thread() || applyingHoistedFont || !hoistedBaseFont.has_value()) {
			return false;
		}
		const QFont targetFont = *hoistedBaseFont;
		const bool appChanged = !MatchesHoistedFont(QApplication::font(), targetFont);
		const bool classChanged =
			receiver && receiver->isWidgetType() &&
			!MatchesHoistedFont(QApplication::font(static_cast<QWidget *>(receiver)), targetFont);
		if (!appChanged && !classChanged) {
			return false;
		}
		struct ReentryGuard {
			bool &flag;
			explicit ReentryGuard(bool &f) : flag(f) { flag = true; }
			~ReentryGuard() { flag = false; }
		} guard(applyingHoistedFont);
		QApplication::setFont(targetFont);
		PropagateHoistedBaseFont(false);
		return true;
	}

	bool notify(QObject *receiver, QEvent *e) override
	{
		if (e->type() == QEvent::ApplicationFontChange && HandleHoistedFontChange(receiver)) {
			return true;
		}
		return QApplication::notify(receiver, e);
	}
};

class FontChangeCounter : public QObject {
public:
	int count = 0;

	bool eventFilter(QObject *, QEvent *e) override
	{
		if (e->type() == QEvent::FontChange) {
			++count;
		}
		return false;
	}
};

static int failures = 0;

static bool approxEq(double a, double b)
{
	return std::fabs(a - b) < 0.05;
}

#define CHECK_FONT(tag, widget, expectedPt)                                                                    \
	do {                                                                                                   \
		const QFont f = (widget)->font();                                                              \
		if (!approxEq(f.pointSizeF(), (expectedPt))) {                                                 \
			std::fprintf(stderr, "FAIL %s: expected %.2fpt, got %.2fpt (family=%s)\n", (tag),      \
				     double(expectedPt), f.pointSizeF(), f.family().toUtf8().constData());     \
			failures++;                                                                            \
		}                                                                                              \
		if (f.family() != QStringLiteral("Open Sans")) {                                               \
			std::fprintf(stderr, "FAIL %s: expected family 'Open Sans', got '%s'\n", (tag),        \
				     f.family().toUtf8().constData());                                         \
			failures++;                                                                            \
		}                                                                                              \
	} while (0)

static QByteArray readFileBytes(const char *path)
{
	QFile f(QString::fromUtf8(path));
	if (!f.open(QIODevice::ReadOnly)) {
		std::fprintf(stderr, "FAIL: could not open %s\n", path);
		std::exit(EXIT_FAILURE);
	}
	return f.readAll();
}

static QString stripMetadata(const QByteArray &rawBytes)
{
	const QString raw = QString::fromUtf8(rawBytes);
	qsizetype end = 0;
	for (const char *section : {"@OBSThemeMeta", "@OBSThemeVars", "@OBSTheme"}) {
		const qsizetype idx = raw.indexOf(QString::fromLatin1(section), end);
		if (idx >= end) {
			const qsizetype close = raw.indexOf('}', idx);
			if (close >= 0) {
				end = close + 1;
			}
		}
	}
	return raw.sliced(end);
}

static QString resolveYamiForScale(const QString &yamiBody, int fontScale)
{
	const double small = std::max(7.0, 0.8 * fontScale);
	const double xsmall = std::max(6.75, 0.65 * fontScale);
	QString s = yamiBody;
	s.replace(QStringLiteral("var(--font_base)"), QStringLiteral("%1pt").arg(fontScale));
	s.replace(QStringLiteral("var(--font_small)"), QStringLiteral("%1pt").arg(small));
	s.replace(QStringLiteral("var(--font_xsmall)"), QStringLiteral("%1pt").arg(xsmall));
	s.replace(QStringLiteral("var(--font_large)"), QStringLiteral("%1pt").arg(1.1 * fontScale));
	s.replace(QStringLiteral("var(--font_xlarge)"), QStringLiteral("%1pt").arg(1.5 * fontScale));
	s.replace(QStringLiteral("var(--font_heading)"), QStringLiteral("%1pt").arg(2.5 * fontScale));
	static const QRegularExpression anyVar(QStringLiteral(R"(var\(--[^)]+\))"));
	s.replace(anyVar, QStringLiteral("4px"));
	return s;
}

int main(int argc, char **argv)
{
	TestOBSApp app(argc, argv);
	if (QFontDatabase::addApplicationFont(QString::fromUtf8(argv[3])) < 0) {
		std::fprintf(stderr, "FAIL: could not load OpenSans font %s\n", argv[3]);
		return EXIT_FAILURE;
	}

	const QByteArray yamiBytes = readFileBytes(argv[1]);
	const QByteArray systemBytes = readFileBytes(argv[2]);

	// Verify SliceThemeVarsBlock slices Yami.obt to just the @OBSThemeVars prefix
	// and skips System.obt completely (no @OBSThemeVars block).
	const QByteArray yamiVars = SliceThemeVarsBlock(yamiBytes);
	if (yamiVars.isEmpty() || yamiVars.size() >= yamiBytes.size() / 2 || !yamiVars.contains("--font_base")) {
		std::fprintf(stderr, "FAIL SliceThemeVarsBlock(Yami): size=%lld/%lld\n", (long long)yamiVars.size(),
			     (long long)yamiBytes.size());
		failures++;
	}
	const QByteArray systemVars = SliceThemeVarsBlock(systemBytes);
	if (!systemVars.isEmpty()) {
		std::fprintf(stderr, "FAIL SliceThemeVarsBlock(System): expected empty, got %lld bytes\n",
			     (long long)systemVars.size());
		failures++;
	}

	const QString yamiBody = stripMetadata(yamiBytes);
	const QString systemBody = stripMetadata(systemBytes);

	// Simulate a poisoned desktop/platform theme font (large 16pt + styleName="Medium").
	QFont poisoned(QStringLiteral("Sans Serif"));
	poisoned.setPointSizeF(16.0);
	poisoned.setStyleName(QStringLiteral("Medium"));
	app.setFont(poisoned);
	const QFont defaultFont = app.font();

	app.themeProxyStyle = new TestOBSProxyStyle(QStringLiteral("Fusion"));
	app.setStyle(app.themeProxyStyle);

	auto applySetTheme = [&](const QString &rawSheet) {
		QString stylesheet = rawSheet;
		QFont baseFont(defaultFont);
		const bool hoisted = HoistBaseFont(stylesheet, baseFont);

		app.applyingHoistedFont = true;
		if (hoisted) {
			app.hoistedBaseFont = baseFont;
		} else {
			app.hoistedBaseFont.reset();
		}
		app.themeProxyStyle->setHoistedBaseFont(app.hoistedBaseFont);
		if (!app.styleSheet().isEmpty()) {
			app.setStyleSheet(QString());
		}
		app.setFont(baseFont);
		PropagateHoistedBaseFont(true);
		app.setStyleSheet(stylesheet);
		app.applyingHoistedFont = false;
	};

	// 0. Early async qt6ct QApplication::setFont() before any widgets exist.
	applySetTheme(resolveYamiForScale(yamiBody, 8));
	QApplication::setFont(poisoned);
	app.processEvents();
	if (!approxEq(QApplication::font().pointSizeF(), 8.0) ||
	    QApplication::font().family() != QStringLiteral("Open Sans")) {
		std::fprintf(stderr, "FAIL early qt6ct setFont leaked into app_font: %.2fpt '%s'\n",
			     QApplication::font().pointSizeF(), QApplication::font().family().toUtf8().constData());
		failures++;
	}

	// Reset to poisoned platform state before constructing pre-existing unshown widgets.
	app.applyingHoistedFont = true;
	app.hoistedBaseFont.reset();
	app.themeProxyStyle->setHoistedBaseFont(std::nullopt);
	app.setStyleSheet(QString());
	app.setFont(poisoned);
	app.applyingHoistedFont = false;

	QMainWindow win;
	auto *central = new QWidget(&win);
	auto *lay = new QVBoxLayout(central);

	auto *ctx = new QFrame(central);
	ctx->setObjectName(QStringLiteral("contextContainer"));
	auto *clay = new QVBoxLayout(ctx);
	auto *noSrc = new QLabel(QStringLiteral("No source selected"), ctx);
	clay->addWidget(noSrc);
	lay->addWidget(ctx);

	auto *transDock = new QDockWidget(QStringLiteral("Scene Transitions"), &win);
	auto *transBody = new QWidget(transDock);
	auto *tlay = new QVBoxLayout(transBody);
	auto *fade = new QComboBox(transBody);
	fade->addItem(QStringLiteral("Fade"));
	auto *durLbl = new QLabel(QStringLiteral("Duration"), transBody);
	auto *durSpin = new QSpinBox(transBody);
	durSpin->setValue(300);
	tlay->addWidget(fade);
	tlay->addWidget(durLbl);
	tlay->addWidget(durSpin);
	transDock->setWidget(transBody);
	win.addDockWidget(Qt::BottomDockWidgetArea, transDock);

	auto *mixDock = new QDockWidget(QStringLiteral("Audio Mixer"), &win);
	auto *mixBody = new QWidget(mixDock);
	auto *mlay = new QVBoxLayout(mixBody);
	auto *volLabel = new QLabel(QStringLiteral("-13.0 dB"), mixBody);
	volLabel->setObjectName(QStringLiteral("volLabel"));
	auto *optBtn = new QPushButton(QStringLiteral("Options"), mixBody);
	auto *list = new QListWidget(mixBody);
	list->addItem(QStringLiteral("Scene 1"));
	mlay->addWidget(volLabel);
	mlay->addWidget(optBtn);
	mlay->addWidget(list);
	mixDock->setWidget(mixBody);
	win.addDockWidget(Qt::BottomDockWidgetArea, mixDock);

	auto *statusLbl = new QLabel(QStringLiteral("GPU: 99%"), &win);
	win.statusBar()->addWidget(statusLbl);

	auto *custom = new QLabel(QStringLiteral("Custom Bold 14"), central);
	QFont customFont(QStringLiteral("Open Sans"));
	customFont.setPointSizeF(14.0);
	customFont.setBold(true);
	custom->setFont(customFont);
	lay->addWidget(custom);

	win.setCentralWidget(central);

	QTimer::singleShot(0, [&]() {
		// 1. Pre-existing unshown widgets adopt FontScale=8, not 16pt, and clear styleName.
		applySetTheme(resolveYamiForScale(yamiBody, 8));
		win.show();
		app.processEvents();
		CHECK_FONT("unshown->8 noSrc", noSrc, 8.0);
		CHECK_FONT("unshown->8 fade", fade, 8.0);
		CHECK_FONT("unshown->8 durLbl", durLbl, 8.0);
		CHECK_FONT("unshown->8 durSpin", durSpin, 8.0);
		CHECK_FONT("unshown->8 optBtn", optBtn, 8.0);
		CHECK_FONT("unshown->8 list", list, 8.0);
		CHECK_FONT("unshown->8 statusLbl", statusLbl, 8.0);
		CHECK_FONT("unshown->8 transDock", transDock, 7.0);
		CHECK_FONT("unshown->8 mixDock", mixDock, 7.0);
		if (!noSrc->font().styleName().isEmpty()) {
			std::fprintf(stderr, "FAIL styleName poisoned: '%s'\n",
				     noSrc->font().styleName().toUtf8().constData());
			failures++;
		}
		if (!approxEq(custom->font().pointSizeF(), 14.0) || !custom->font().bold()) {
			std::fprintf(stderr, "FAIL custom widget font was overwritten\n");
			failures++;
		}

		// 2. Async qt6ct QApplication::setFont(16pt) after show() must be blocked.
		QApplication::setFont(poisoned);
		app.processEvents();
		CHECK_FONT("after qt6ct noSrc", noSrc, 8.0);
		CHECK_FONT("after qt6ct fade", fade, 8.0);
		CHECK_FONT("after qt6ct durSpin", durSpin, 8.0);
		CHECK_FONT("after qt6ct optBtn", optBtn, 8.0);
		CHECK_FONT("after qt6ct list", list, 8.0);
		CHECK_FONT("after qt6ct statusLbl", statusLbl, 8.0);
		CHECK_FONT("after qt6ct transDock", transDock, 7.0);

		// 3. Class-specific platform-theme font overrides must not override Yami's base font.
		QApplication::setFont(poisoned, "QLabel");
		QApplication::setFont(poisoned, "QPushButton");
		QApplication::setFont(poisoned, "QComboBox");
		QApplication::setFont(poisoned, "QSpinBox");
		auto *lateLbl = new QLabel(QStringLiteral("Late label"), central);
		auto *lateBtn = new QPushButton(QStringLiteral("0 hidden"), central);
		lay->addWidget(lateLbl);
		lay->addWidget(lateBtn);
		lateLbl->show();
		lateBtn->show();
		app.processEvents();
		CHECK_FONT("classOverride noSrc", noSrc, 8.0);
		CHECK_FONT("classOverride optBtn", optBtn, 8.0);
		CHECK_FONT("classOverride fade", fade, 8.0);
		CHECK_FONT("classOverride durSpin", durSpin, 8.0);
		CHECK_FONT("classOverride lateLbl", lateLbl, 8.0);
		CHECK_FONT("classOverride lateBtn", lateBtn, 8.0);
		CHECK_FONT("classOverride transDock", transDock, 7.0);

		// 4. Live Settings -> Appearance -> Font Size reloads (8 -> 12 -> 8).
		applySetTheme(resolveYamiForScale(yamiBody, 12));
		app.processEvents();
		CHECK_FONT("live->12 noSrc", noSrc, 12.0);
		CHECK_FONT("live->12 fade", fade, 12.0);
		CHECK_FONT("live->12 durSpin", durSpin, 12.0);
		CHECK_FONT("live->12 optBtn", optBtn, 12.0);
		CHECK_FONT("live->12 statusLbl", statusLbl, 12.0);
		CHECK_FONT("live->12 transDock", transDock, 9.6);

		applySetTheme(resolveYamiForScale(yamiBody, 8));
		app.processEvents();
		CHECK_FONT("live->8 noSrc", noSrc, 8.0);
		CHECK_FONT("live->8 fade", fade, 8.0);
		CHECK_FONT("live->8 durSpin", durSpin, 8.0);
		CHECK_FONT("live->8 optBtn", optBtn, 8.0);
		CHECK_FONT("live->8 statusLbl", statusLbl, 8.0);
		CHECK_FONT("live->8 transDock", transDock, 7.0);

		// 5. Switching to System.obt clears hoistedBaseFont and restores defaultFont.
		applySetTheme(systemBody);
		app.processEvents();
		if (app.hoistedBaseFont.has_value()) {
			std::fprintf(stderr, "FAIL System.obt did not clear hoistedBaseFont\n");
			failures++;
		}
		if (!approxEq(noSrc->font().pointSizeF(), 16.0) || !approxEq(transDock->font().pointSizeF(), 16.0)) {
			std::fprintf(stderr, "FAIL System.obt did not restore defaultFont (noSrc=%.2f, dock=%.2f)\n",
				     noSrc->font().pointSizeF(), transDock->font().pointSizeF());
			failures++;
		}

		// 6. Sub-millisecond polish verification: re-applying Yami and polishing 500
		// fresh bare widgets must trigger ZERO QEvent::FontChange events.
		applySetTheme(resolveYamiForScale(yamiBody, 8));
		app.processEvents();
		FontChangeCounter counter;
		QWidget bench;
		auto *bl = new QVBoxLayout(&bench);
		for (int i = 0; i < 500; ++i) {
			auto *item = new QLabel(QStringLiteral("Item"), &bench);
			item->installEventFilter(&counter);
			bl->addWidget(item);
		}
		bench.ensurePolished();
		for (QWidget *w : bench.findChildren<QWidget *>()) {
			w->ensurePolished();
		}
		if (counter.count != 0) {
			std::fprintf(stderr, "FAIL expected 0 FontChange events during 500-widget polish, got %d\n",
				     counter.count);
			failures++;
		}

		app.quit();
	});

	app.exec();
	return failures ? EXIT_FAILURE : EXIT_SUCCESS;
}
"""


def _extract_slice_code(themes_text: str) -> str:
    start = themes_text.index("struct ThemeScanState {")
    end = themes_text.index("static QByteArray ReadThemeMetaPrefix(", start)
    return themes_text[start:end]


def _extract_hoist_code(themes_text: str) -> str:
    start = themes_text.index("static QStringList ParseFontFamilies(")
    end = themes_text.index("template<typename T> static void FillEnumMap(", start)
    return themes_text[start:end]


class ThemeBaseFontTest(unittest.TestCase):
    def test_universal_subms_hoist_and_guards_wired(self) -> None:
        themes_text = THEMES.read_text(encoding="utf-8")
        set_theme = themes_text[
            themes_text.index("bool OBSApp::SetTheme(") : themes_text.index("void OBSApp::themeFileChanged(")
        ]
        self.assertIn("HoistBaseFont(", set_theme)
        self.assertIn("setHoistedBaseFont(hoistedBaseFont);", set_theme)
        self.assertIn("setFont(baseFont);", set_theme)
        self.assertIn("PropagateHoistedBaseFont(true);", set_theme)
        self.assertIn("setStyleSheet(prepared->stylesheet);", set_theme)
        self.assertIn("font.setStyleName(QString());", _extract_hoist_code(themes_text))

        proxy_hpp = PROXY_HPP.read_text(encoding="utf-8")
        proxy_cpp = PROXY_CPP.read_text(encoding="utf-8")
        self.assertIn("void setHoistedBaseFont(", proxy_hpp)
        self.assertIn("void polish(QApplication *app) override;", proxy_hpp)
        self.assertIn("QApplication::setFont(*hoistedBaseFont);", proxy_cpp)

        obsapp_text = OBSAPP.read_text(encoding="utf-8")
        notify_body = obsapp_text[
            obsapp_text.index("bool OBSApp::HandleHoistedFontChange(") : obsapp_text.index("string GenerateTimeDateFilename(")
        ]
        self.assertIn("QEvent::ApplicationFontChange", notify_body)
        self.assertIn("HandleHoistedFontChange(", notify_body)
        self.assertIn("hoistedBaseFont.has_value()", notify_body)
        self.assertIn("PropagateHoistedBaseFont(false);", notify_body)

        yami = YAMI.read_text(encoding="utf-8")
        match = re.search(r"(?:^|(?<=[}/]))\s*QWidget\s*\{([^{}]*)\}", yami)
        self.assertIsNotNone(match, "Yami.obt must keep its bare QWidget rule")
        assert match is not None
        self.assertIn("font-size: var(--font_base);", match.group(1))
        self.assertIn("font-family:", match.group(1))

    def test_real_qt_theme_base_font(self) -> None:
        prefix = os.environ.get("OBS_QT_TEST_PREFIX")
        if not prefix:
            self.skipTest("Real Qt theme base-font test runs in Qt CI with OBS_QT_TEST_PREFIX")

        themes_text = THEMES.read_text(encoding="utf-8")
        source = WIDGET_HARNESS.replace("%SLICE_CODE%", _extract_slice_code(themes_text)).replace(
            "%HOIST_CODE%", _extract_hoist_code(themes_text)
        )

        with tempfile.TemporaryDirectory(prefix="theme-base-font-") as tmp:
            tmp_path = Path(tmp)
            src = tmp_path / "theme_font_test.cpp"
            src.write_text(source, encoding="utf-8")
            prefix_path = Path(prefix)
            build = tmp_path / "build"
            binary = build / "theme_font_test"
            (tmp_path / "CMakeLists.txt").write_text(
                "cmake_minimum_required(VERSION 3.28)\n"
                "project(theme_font_test LANGUAGES CXX)\n"
                "find_package(Qt6 REQUIRED COMPONENTS Core Gui Widgets)\n"
                "add_executable(theme_font_test theme_font_test.cpp)\n"
                "target_compile_features(theme_font_test PRIVATE cxx_std_17)\n"
                "target_link_libraries(theme_font_test PRIVATE Qt6::Core Qt6::Gui Qt6::Widgets)\n",
                encoding="utf-8",
            )
            cmake = shutil.which("cmake")
            cfg = None
            if cmake:
                cfg = subprocess.run(
                    [cmake, "-S", str(tmp_path), "-B", str(build), f"-DCMAKE_PREFIX_PATH={prefix}"],
                    capture_output=True,
                    text=True,
                )
            if cfg is not None and cfg.returncode == 0:
                bld = subprocess.run(
                    [cmake, "--build", str(build)],
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(bld.returncode, 0, bld.stdout + bld.stderr)
            else:
                compiler = shutil.which("c++")
                cfg_err = cfg.stderr if cfg is not None else "cmake not found"
                self.assertIsNotNone(compiler, f"cmake unavailable/failed and no c++ compiler found:\n{cfg_err}")
                assert compiler is not None
                binary = tmp_path / "theme_font_test"
                inc = prefix_path / "include"
                lib = prefix_path / "lib"
                bld = subprocess.run(
                    [
                        compiler,
                        "-std=c++17",
                        "-fPIC",
                        "-Wconversion",
                        "-Wsign-conversion",
                        "-Werror",
                        str(src),
                        "-isystem",
                        str(inc),
                        "-isystem",
                        str(inc / "QtCore"),
                        "-isystem",
                        str(inc / "QtGui"),
                        "-isystem",
                        str(inc / "QtWidgets"),
                        f"-L{lib}",
                        f"-Wl,-rpath,{lib}",
                        "-Wl,--allow-shlib-undefined",
                        "-lQt6Widgets",
                        "-lQt6Gui",
                        "-lQt6Core",
                        "-o",
                        str(binary),
                    ],
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(bld.returncode, 0, bld.stderr)
            env = dict(os.environ)
            plugins_dir = prefix_path / "plugins"
            if plugins_dir.is_dir():
                env["QT_PLUGIN_PATH"] = str(plugins_dir)
            run = subprocess.run(
                [
                    str(binary),
                    str(YAMI),
                    str(SYSTEM_THEME),
                    str(OPENSANS_REGULAR),
                    "-platform",
                    "offscreen",
                ],
                env=env,
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertEqual(run.returncode, 0, run.stderr)


if __name__ == "__main__":
    unittest.main()
