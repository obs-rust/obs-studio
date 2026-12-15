#!/usr/bin/env -S uv run --script
"""Regression tests for OBS theme base-font application (#6891).

Mixing ``QApplication::setFont`` with ``QApplication::setStyleSheet`` (by
stripping ``font-size``/``font-family`` from Yami's bare ``QWidget`` rule via
``HoistBaseFont``) breaks Qt's ``QStyleSheetStyle`` contract: pre-existing
unshown widgets and widgets under class-specific platform-theme font overrides
stay stuck at the platform/prior font size while widgets with explicit QSS
``font-size`` rules (``QDockWidget``, ``InfoChip``, ``VolumeName QLabel``,
``VolumeControl #volLabel``, ``VolumeMeter``) scale normally.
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
YAMI = ROOT / "frontend/data/themes/Yami.obt"
OPENSANS_REGULAR = ROOT / "frontend/forms/fonts/OpenSans-Regular.ttf"

WIDGET_HARNESS = r"""
#include <QApplication>
#include <QComboBox>
#include <QDockWidget>
#include <QFile>
#include <QFont>
#include <QFontDatabase>
#include <QFrame>
#include <QLabel>
#include <QMainWindow>
#include <QProxyStyle>
#include <QPushButton>
#include <QRegularExpression>
#include <QSpinBox>
#include <QStatusBar>
#include <QString>
#include <QStringList>
#include <QTimer>
#include <QVBoxLayout>
#include <QWidget>
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>

%HOIST_CODE%

static int failures = 0;

static bool approxEq(double a, double b)
{
	return std::fabs(a - b) < 0.05;
}

#define CHECK_FONT(tag, widget, expectedPt)                                                                        \
	do {                                                                                                       \
		const QFont f = (widget)->font();                                                                  \
		if (!approxEq(f.pointSizeF(), (expectedPt))) {                                                     \
			std::fprintf(stderr, "FAIL %s: expected %.2fpt, got %.2fpt (family=%s)\n", (tag),          \
				     double(expectedPt), f.pointSizeF(), f.family().toUtf8().constData());         \
			failures++;                                                                                \
		}                                                                                                  \
		if (f.family() != QStringLiteral("Open Sans")) {                                                   \
			std::fprintf(stderr, "FAIL %s: expected family 'Open Sans', got '%s'\n", (tag),            \
				     f.family().toUtf8().constData());                                             \
			failures++;                                                                                \
		}                                                                                                  \
	} while (0)

static QString loadYamiBody(const char *path)
{
	QFile f(QString::fromUtf8(path));
	if (!f.open(QIODevice::ReadOnly)) {
		std::fprintf(stderr, "FAIL: could not open %s\n", path);
		std::exit(EXIT_FAILURE);
	}
	const QString raw = QString::fromUtf8(f.readAll());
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
	QApplication app(argc, argv);
	if (QFontDatabase::addApplicationFont(QString::fromUtf8(argv[2])) < 0) {
		std::fprintf(stderr, "FAIL: could not load OpenSans font %s\n", argv[2]);
		return EXIT_FAILURE;
	}

	const QString yamiBody = loadYamiBody(argv[1]);
	app.setStyle(new QProxyStyle(QStringLiteral("Fusion")));

	// Simulate a desktop / platform theme with a large default font (e.g. Omarchy / qt6ct / gtk3).
	QFont largePlatformFont(QStringLiteral("Sans Serif"));
	largePlatformFont.setPointSizeF(16.0);
	app.setFont(largePlatformFont);
	const QFont defaultFont = app.font();

	auto applySetTheme = [&](int fontScale) {
		app.setStyleSheet(QString());
		QString stylesheet = resolveYamiForScale(yamiBody, fontScale);
#ifdef OBS_TEST_USES_HOIST_BASE_FONT
		QFont baseFont(defaultFont);
		HoistBaseFont(stylesheet, baseFont);
		app.setFont(baseFont);
#else
		(void)defaultFont;
#endif
		app.setStyleSheet(stylesheet);
	};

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
	mlay->addWidget(volLabel);
	mlay->addWidget(optBtn);
	mixDock->setWidget(mixBody);
	win.addDockWidget(Qt::BottomDockWidgetArea, mixDock);

	auto *statusLbl = new QLabel(QStringLiteral("GPU: 99%"), &win);
	win.statusBar()->addWidget(statusLbl);

	win.setCentralWidget(central);

	QTimer::singleShot(0, [&]() {
		// 1. Pre-existing unshown widgets must adopt FontScale=8, not stay at 16pt.
		applySetTheme(8);
		win.show();
		app.processEvents();
		CHECK_FONT("unshown->8 noSrc", noSrc, 8.0);
		CHECK_FONT("unshown->8 fade", fade, 8.0);
		CHECK_FONT("unshown->8 durLbl", durLbl, 8.0);
		CHECK_FONT("unshown->8 durSpin", durSpin, 8.0);
		CHECK_FONT("unshown->8 optBtn", optBtn, 8.0);
		CHECK_FONT("unshown->8 statusLbl", statusLbl, 8.0);
		CHECK_FONT("unshown->8 transDock", transDock, 7.0);
		CHECK_FONT("unshown->8 mixDock", mixDock, 7.0);

		// 2. Live Settings -> Appearance -> Font Size reloads (8 -> 12 -> 8).
		applySetTheme(12);
		app.processEvents();
		CHECK_FONT("live->12 noSrc", noSrc, 12.0);
		CHECK_FONT("live->12 fade", fade, 12.0);
		CHECK_FONT("live->12 durSpin", durSpin, 12.0);
		CHECK_FONT("live->12 optBtn", optBtn, 12.0);
		CHECK_FONT("live->12 statusLbl", statusLbl, 12.0);
		CHECK_FONT("live->12 transDock", transDock, 9.6);

		applySetTheme(8);
		app.processEvents();
		CHECK_FONT("live->8 noSrc", noSrc, 8.0);
		CHECK_FONT("live->8 fade", fade, 8.0);
		CHECK_FONT("live->8 durSpin", durSpin, 8.0);
		CHECK_FONT("live->8 optBtn", optBtn, 8.0);
		CHECK_FONT("live->8 statusLbl", statusLbl, 8.0);
		CHECK_FONT("live->8 transDock", transDock, 7.0);

		// 3. Class-specific platform-theme font overrides must not override Yami's base font.
		QApplication::setFont(largePlatformFont, "QLabel");
		QApplication::setFont(largePlatformFont, "QPushButton");
		QApplication::setFont(largePlatformFont, "QComboBox");
		QApplication::setFont(largePlatformFont, "QSpinBox");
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

		app.quit();
	});

	app.exec();
	return failures ? EXIT_FAILURE : EXIT_SUCCESS;
}
"""


def _hoist_code_if_present(themes_text: str) -> str:
    if "HoistBaseFont(" not in themes_text:
        return ""
    start = themes_text.index("static QStringList ParseFontFamilies(")
    end = themes_text.index("template<typename T> static void FillEnumMap(", start)
    return "#define OBS_TEST_USES_HOIST_BASE_FONT 1\n" + themes_text[start:end]


class ThemeBaseFontTest(unittest.TestCase):
    def test_set_theme_keeps_base_font_in_stylesheet(self) -> None:
        text = THEMES.read_text(encoding="utf-8")
        body = text[text.index("bool OBSApp::SetTheme(") : text.index("void OBSApp::themeFileChanged(")]
        self.assertNotIn("HoistBaseFont(", body)
        self.assertNotIn("setFont(", body)
        self.assertIn("setStyleSheet(stylesheet);", body)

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

        hoist_code = _hoist_code_if_present(THEMES.read_text(encoding="utf-8"))
        source = WIDGET_HARNESS.replace("%HOIST_CODE%", hoist_code)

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
                        str(src),
                        f"-I{inc}",
                        f"-I{inc / 'QtCore'}",
                        f"-I{inc / 'QtGui'}",
                        f"-I{inc / 'QtWidgets'}",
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
