#!/usr/bin/env -S uv run --script
"""DROBS: the theme's base QWidget font becomes the application font.

A font-family/font-size on the bare ``QWidget`` rule made Qt resolve a font
for every styled widget, which cost 300-700 ms while the main window was built
on Windows. ``HoistBaseFont`` moves that font out of the stylesheet; this test
compiles it against QtCore/QtGui and checks what it moves and what it leaves.
"""
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
THEMES = ROOT / 'frontend/OBSApp_Themes.cpp.hpp'
YAMI = ROOT / 'frontend/data/themes/Yami.obt'

HARNESS = r'''
#include <QFont>
#include <QGuiApplication>
#include <QRegularExpression>
#include <QString>
#include <QStringList>
#include <cstdio>
#include <cstdlib>
%s
static int failures = 0;
#define CHECK(c) do { if (!(c)) { std::fprintf(stderr, "FAIL line %%d: %%s\n", __LINE__, #c); failures++; } } while (0)
static QString cpp(const char *s) { return QString::fromUtf8(s); }
int main(int argc, char **argv)
{
	QGuiApplication app(argc, argv);
	{
		QString qss = cpp("/* c */\nQWidget {\n    color: #fff;\n    font-size: 10pt;\n    font-family: 'Open Sans', \"Helvetica\", sans-serif;\n}\n"
				  "QWidget:disabled {\n    font-size: 3pt;\n}\nQListView QWidget {\n    font-size: 4pt;\n}\n"
				  "QDialog,\nQWidget {\n    font-size: 5pt;\n}\n.text-small {\n    font-size: 8pt;\n}\n");
		QFont font;
		CHECK(HoistBaseFont(qss, font));
		CHECK(font.families() == (QStringList{"Open Sans", "Helvetica", "sans-serif"}));
		CHECK(font.pointSizeF() == 10.0);
		CHECK(!qss.contains("font-family"));
		CHECK(!qss.contains("10pt"));
		CHECK(qss.contains("color: #fff;"));
		CHECK(qss.contains("3pt") && qss.contains("4pt") && qss.contains("5pt") && qss.contains("8pt"));
	}
	{
		QString qss = cpp("QWidget{font-size:13px;}\nQLabel { color: red; }\n");
		QFont font;
		CHECK(HoistBaseFont(qss, font));
		CHECK(font.pixelSize() == 13);
		CHECK(qss == cpp("QWidget{}\nQLabel { color: red; }\n"));
	}
	{
		QString qss = cpp("QWidget { color: red; }\nQPushButton { font-size: 9pt; }\n");
		const QString before = qss;
		QFont font;
		CHECK(!HoistBaseFont(qss, font));
		CHECK(qss == before);
	}
	{
		QFile yami(argv[1]);
		yami.open(QIODevice::ReadOnly);
		QString qss = QString::fromUtf8(yami.readAll());
		qss.replace(QRegularExpression(QStringLiteral(R"(var\(--font_base\))")), QStringLiteral("10pt"));
		QFont font;
		CHECK(HoistBaseFont(qss, font));
		CHECK(font.families().value(0) == QStringLiteral("Open Sans"));
		CHECK(font.pointSizeF() == 10.0);
		const QRegularExpression base(QStringLiteral(R"((?:^|(?<=[}/]))\s*QWidget\s*\{([^{}]*)\})"));
		auto it = base.globalMatch(qss);
		int rules = 0;
		while (it.hasNext()) {
			const QString body = it.next().captured(1);
			rules++;
			CHECK(!body.contains("font-family") && !body.contains("font-size"));
		}
		CHECK(rules >= 1);
	}
	return failures ? EXIT_FAILURE : EXIT_SUCCESS;
}
'''


def hoist_source():
    text = THEMES.read_text()
    start = text.index('static QStringList ParseFontFamilies(')
    end = text.index('template<typename T> static void FillEnumMap(', start)
    return text[start:end]


class ThemeBaseFontTest(unittest.TestCase):
    def test_set_theme_hoists_base_font_before_stylesheet(self):
        text = THEMES.read_text()
        body = text[text.index('bool OBSApp::SetTheme('):]
        hoist = body.index('HoistBaseFont(stylesheet, baseFont);')
        self.assertLess(body.index('setFont(baseFont);'), body.index('setStyleSheet(stylesheet);'))
        self.assertLess(hoist, body.index('setFont(baseFont);'))
        self.assertIn('defaultFont = font();', text)

    def test_hoist_base_font(self):
        compiler = shutil.which('c++')
        flags = subprocess.run(['pkg-config', '--cflags', '--libs', 'Qt6Gui'],
                               capture_output=True, text=True)
        if not compiler or flags.returncode:
            raise unittest.SkipTest('C++ compiler or Qt6Gui unavailable')
        with tempfile.TemporaryDirectory(prefix='theme-font-') as tmp:
            src = Path(tmp) / 'hoist.cpp'
            src.write_text('#include <QFile>\n#include <cmath>\n' + HARNESS % hoist_source())
            binary = Path(tmp) / 'hoist'
            build = subprocess.run([compiler, '-std=c++17', '-fPIC', str(src), '-o', str(binary),
                                    *flags.stdout.split()], capture_output=True, text=True)
            self.assertEqual(build.returncode, 0, build.stderr)
            run = subprocess.run([str(binary), str(YAMI), '-platform', 'offscreen'],
                                 capture_output=True, text=True, timeout=30)
            self.assertEqual(run.returncode, 0, run.stderr)


if __name__ == '__main__':
    unittest.main()
