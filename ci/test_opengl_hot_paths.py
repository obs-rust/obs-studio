"""Runs libobs-opengl/test_hot_paths.py with the ci/ self-tests (#8017).

The script compiles the OpenGL backend's hot functions against counting
stubs, without a GL display. Nothing ran it, so #7428 broke test_upload
unnoticed. Loading its test case here puts it in ./lint and the Checks job.

Run: uv run python -m unittest ci/test_opengl_hot_paths.py
"""

import importlib.util
import shutil
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "libobs-opengl" / "test_hot_paths.py"

spec = importlib.util.spec_from_file_location("opengl_hot_paths", SCRIPT)
hot_paths = importlib.util.module_from_spec(spec)
spec.loader.exec_module(hot_paths)


@unittest.skipUnless(shutil.which("cc"), "needs a C compiler (cc)")
class OpenGLHotPaths(hot_paths.HotPaths):
    pass


if __name__ == "__main__":
    unittest.main()
