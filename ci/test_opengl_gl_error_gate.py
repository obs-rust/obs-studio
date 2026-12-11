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


def helper_source(name: str) -> str:
    text = (ROOT / "libobs-opengl/gl-helpers.h").read_text()
    start = text.index(f"static inline bool {name}(")
    end = text.index("\n}\n", start) + 3
    return text[start:end]


def helpers_source() -> str:
    return helper_source("gl_success") + helper_source("gl_success_hot")


def creation_source() -> str:
    text = (ROOT / "libobs-opengl/gl-helpers.h").read_text()
    start = text.index("static inline void gl_clear_errors(")
    end = text.index("\n}\n", start) + 3
    return helper_source("gl_success") + text[start:end]


# A queued error left by an unchecked hot call must not fail the next
# checked creation call: the creation path drains it before its own call.
STALE_HARNESS = r"""
#include <stdbool.h>
#include <stdio.h>
#define GL_NO_ERROR 0
#define GL_INVALID_ENUM 0x0500
#define LOG_ERROR 1
#define LOG_DEBUG 2
typedef unsigned GLenum;
static int queued;
static GLenum glGetError(void) { if (queued) { queued--; return GL_INVALID_ENUM; } return GL_NO_ERROR; }
static const char *gl_error_to_str(GLenum e) { (void)e; return ""; }
static void blog(int l, const char *f, ...) { (void)l; (void)f; }
%s
int main(void) {
    queued = 1;          /* stale error from an unchecked hot call */
    gl_clear_errors();   /* creation path drains before its call */
    /* the creation call itself raises nothing */
    printf("%%d", gl_success("glTexImage2D") ? 1 : 0);
    return 0;
}
"""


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
int main(int argc, char **argv) {
    (void)argv;
    if (argc > 1) (void)gl_success_hot("x"); else (void)gl_success("x");
    printf("%%d", calls);
    return 0;
}
"""


@unittest.skipIf(host.is_windows(), "fixture compiles with a Unix C compiler")
class GlErrorGateTest(unittest.TestCase):
    def run_with(self, *defines: str, hot: bool = True) -> int:
        cc = shutil.which("cc") or shutil.which("gcc") or shutil.which("clang")
        if cc is None:
            self.skipTest("no C compiler")
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "t.c"
            exe = Path(tmp) / "t"
            src.write_text(HARNESS % helpers_source())
            subprocess.run([cc, *defines, "-o", str(exe), str(src)], check=True)
            out = subprocess.run([str(exe), *(["hot"] if hot else [])], check=True, capture_output=True, text=True)
            return int(out.stdout)

    def test_release_hot_path_never_calls_glgeterror(self):
        self.assertEqual(self.run_with(), 0)

    def test_release_creation_path_still_checks_errors(self):
        self.assertEqual(self.run_with(hot=False), 1)

    def test_stale_hot_error_does_not_fail_creation_check(self):
        cc = shutil.which("cc") or shutil.which("gcc") or shutil.which("clang")
        if cc is None:
            self.skipTest("no C compiler")
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "s.c"
            exe = Path(tmp) / "s"
            src.write_text(STALE_HARNESS % creation_source())
            subprocess.run([cc, "-o", str(exe), str(src)], check=True)
            out = subprocess.run([str(exe)], check=True, capture_output=True, text=True)
            self.assertEqual(out.stdout, "1")

    def test_creation_calls_drain_stale_errors_first(self):
        """Every checked creation call in libobs-opengl drains first."""
        call = "glTexImage2D(target"
        text = (ROOT / "libobs-opengl/gl-helpers.c.h").read_text()
        before = text[: text.index(call)].rstrip().splitlines()[-1]
        self.assertIn("gl_clear_errors();", before)

    def test_debug_build_checks_errors(self):
        self.assertEqual(self.run_with("-D_DEBUG"), 1)

    def test_opt_in_define_checks_errors(self):
        self.assertEqual(self.run_with("-DOBS_GL_CHECK_ERRORS"), 1)


if __name__ == "__main__":
    unittest.main()
