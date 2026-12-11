#!/usr/bin/env -S uv run --script
"""glGetError() stays out of release libobs-opengl builds (#6561).

Every glGetError() forces a synchronous flush under Mesa glthread and NVIDIA
threaded optimization. gl_success() must only query it in debug builds
(_DEBUG) or when OBS_GL_CHECK_ERRORS is defined.
"""

from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

import host_platform as host

ROOT = Path(__file__).resolve().parent.parent


def gl_success_source() -> str:
    text = (ROOT / "libobs-opengl/gl-helpers.h").read_text()
    start = text.index("static inline bool gl_success(")
    end = text.index("\n}\n", start) + 3
    return text[start:end]


HARNESS = r"""
#include <stdbool.h>
#include <stdio.h>
#define GL_NO_ERROR 0
#define LOG_ERROR 1
typedef unsigned GLenum;
static int calls;
static GLenum glGetError(void) { calls++; return GL_NO_ERROR; }
static const char *gl_error_to_str(GLenum e) { (void)e; return ""; }
static void blog(int l, const char *f, ...) { (void)l; (void)f; }
%s
int main(void) { (void)gl_success("x"); printf("%%d", calls); return 0; }
"""


@unittest.skipIf(host.is_windows(), "fixture compiles with a Unix C compiler")
class GlErrorGateTest(unittest.TestCase):
    def run_with(self, *defines: str) -> int:
        cc = shutil.which("cc") or shutil.which("gcc") or shutil.which("clang")
        if cc is None:
            self.skipTest("no C compiler")
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "t.c"
            exe = Path(tmp) / "t"
            src.write_text(HARNESS % gl_success_source())
            subprocess.run([cc, *defines, "-o", str(exe), str(src)], check=True)
            out = subprocess.run([str(exe)], check=True, capture_output=True, text=True)
            return int(out.stdout)

    def test_release_build_never_calls_glgeterror(self):
        self.assertEqual(self.run_with(), 0)

    def test_debug_build_checks_errors(self):
        self.assertEqual(self.run_with("-D_DEBUG"), 1)

    def test_opt_in_define_checks_errors(self):
        self.assertEqual(self.run_with("-DOBS_GL_CHECK_ERRORS"), 1)


if __name__ == "__main__":
    unittest.main()
