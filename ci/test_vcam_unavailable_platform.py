#!/usr/bin/env -S uv run --script
"""Each host says why it has no Virtual Camera, or keeps the button hidden (#8466)."""

from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
SIGNATURE = "VCamUnavailableHint GetPlatformVCamUnavailableHint()"
HOSTS = ("x11.cpp", "windows.cpp", "osx.mm")


def host_function(host: str) -> str:
    text = (ROOT / f"frontend/utility/platform-{host}.hpp").read_text(encoding="utf-8")
    start = text.find(SIGNATURE + "\n{")
    if start < 0:
        raise AssertionError(f"platform-{host}.hpp does not define {SIGNATURE}")
    return text[start : text.index("\n}\n", start) + 3]


def hint(host: str, flags: list[str], *, plugin: bool) -> tuple[str, str]:
    """The text key and the link that the host gives, both empty for no hint."""
    compiler = shutil.which("c++")
    if not compiler:
        raise unittest.SkipTest("C++ compiler unavailable")
    program = f"""
#include "{ROOT}/frontend/utility/VCamUnavailable.hpp"
#include <cstdio>
#include <cstring>
struct obs_module_t;
obs_module_t *obs_get_module(const char *name)
{{
    static char module;
    return {str(plugin).lower()} && !std::strcmp(name, "linux-v4l2")
        ? reinterpret_cast<obs_module_t *>(&module) : nullptr;
}}
{host_function(host)}
int main()
{{
    VCamUnavailableHint hint = GetPlatformVCamUnavailableHint();
    std::printf("%s\\n%s\\n", hint.text ? hint.text : "", hint.helpUrl ? hint.helpUrl : "");
}}
"""
    with tempfile.TemporaryDirectory(prefix="obs-vcam-hint-") as tmp:
        source, binary = Path(tmp) / "hint.cpp", Path(tmp) / "hint"
        source.write_text(program, encoding="utf-8")
        subprocess.run([compiler, "-std=c++17", *flags, str(source), "-o", str(binary)], check=True)
        output = subprocess.run([str(binary)], check=True, capture_output=True, text=True).stdout
    text, url, _ = output.split("\n")
    return text, url


class VCamUnavailableHintTest(unittest.TestCase):
    def test_every_host_answers(self) -> None:
        header = (ROOT / "frontend/utility/platform.hpp").read_text(encoding="utf-8")
        self.assertTrue(SIGNATURE + ";" in header, f"platform.hpp does not declare {SIGNATURE}")
        for host in HOSTS:
            with self.subTest(host=host):
                host_function(host)

    def test_linux_names_the_kernel_module(self) -> None:
        text, url = hint("x11.cpp", ["-D__linux__"], plugin=True)
        locale = (ROOT / "frontend/data/locale/en-US.ini").read_text(encoding="utf-8")
        self.assertRegex(locale, rf'(?m)^{re.escape(text)}=".*v4l2loopback.*"$')
        # The link opens a section that exists in the install guide.
        page, anchor = url.split("#")
        self.assertEqual(page, "https://github.com/obs-rust/obs-studio/blob/master/docs/install.md")
        headings = re.findall(r"(?m)^#+ (.+)$", (ROOT / "docs/install.md").read_text(encoding="utf-8"))
        anchors = [re.sub(r"[^\w\- ]", "", heading.lower()).replace(" ", "-") for heading in headings]
        self.assertIn(anchor, anchors)

    def test_no_hint_when_the_module_is_not_the_cause(self) -> None:
        self.assertEqual(hint("x11.cpp", ["-D__linux__"], plugin=False), ("", ""))
        self.assertEqual(hint("x11.cpp", ["-U__linux__"], plugin=True), ("", ""))

    def test_the_main_window_asks_the_host(self) -> None:
        startup = (ROOT / "frontend/widgets/OBSBasic.cpp.hpp").read_text(encoding="utf-8")
        call = "emit VirtualCamUnavailable(GetPlatformVCamUnavailableHint());"
        self.assertTrue(call in startup, "OBSBasic::OBSInit() does not ask the host for a hint")


if __name__ == "__main__":
    unittest.main()
