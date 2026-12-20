#!/usr/bin/env -S uv run --script
"""The libobs lib-module cache keys modules by what they compile (#3262).

    uv run python -m unittest ci/test_libobs_modules_cache.py

ci/libobs_modules.py keys each lib-module by its compile commands, the
files they read and the compiler. These tests build a tiny fake tree (a
compile_commands.json over two groups in two modules, compiled by the host
C compiler) and check that the key:

- is the same in two build dirs of one checkout;
- changes for the module whose header changed, and only for it;
- ignores the compiler launcher and a cache hit's probe target name.

They also check that libobs/cmake/modules.cmake imports a hit, and that the
C reference's ported groups are a cached module too (#7261).
"""

from __future__ import annotations

import importlib.util
import json
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SPEC = importlib.util.spec_from_file_location("libobs_modules", ROOT / "ci" / "libobs_modules.py")
assert SPEC and SPEC.loader
mods = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(mods)

CC = shutil.which("cc") or shutil.which("gcc") or shutil.which("clang")
GCC = CC and "Free Software Foundation" in subprocess.run(
    [CC, "--version"], capture_output=True, text=True, check=True
).stdout


def fake_tree(base: Path, build_name: str, launcher: str | None = None, target_suffix: str = "") -> tuple[Path, Path]:
    source = base / "src"
    (source / "libobs" / "build").mkdir(parents=True, exist_ok=True)
    (source / "libobs" / "util").mkdir(parents=True, exist_ok=True)
    (source / "libobs" / "util" / "a.h").write_text("int a(void);\n") if not (
        source / "libobs" / "util" / "a.h"
    ).exists() else None
    (source / "libobs" / "graphics.h").write_text("int g(void);\n") if not (
        source / "libobs" / "graphics.h"
    ).exists() else None
    groups = {"core": "util/a.h", "graphics": "graphics.h"}
    build = base / build_name
    build.mkdir(exist_ok=True)
    entries = []
    for group, header in groups.items():
        src = source / "libobs" / "build" / f"libobs.{group}+.h.c"
        src.write_text(f'#include "{header}"\n')
        module = "core" if group == "core" else "graphics"
        obj = f"libobs/CMakeFiles/libobs-mod-{module}{target_suffix}.dir/build/libobs.{group}+.h.c.o"
        args = [*([launcher] if launcher else []), CC, f"-I{source}/libobs", f"-I{build}/config", "-O2", "-o", obj, "-c", str(src)]
        entries.append({"directory": str(build), "file": str(src), "output": obj, "arguments": args})
    (build / "compile_commands.json").write_text(json.dumps(entries))
    return source, build


@unittest.skipUnless(CC, "no C compiler")
class KeyTest(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp)

    def keys(self, build: Path, source: Path) -> dict[str, str]:
        return mods.keys(build, source)

    def test_two_build_dirs_agree(self):
        source, one = fake_tree(self.tmp, "b1")
        _, two = fake_tree(self.tmp, "b2")
        k1 = self.keys(one, source)
        self.assertEqual(set(k1), {"core", "graphics"})
        self.assertEqual(k1, self.keys(two, source))

    def test_a_header_edit_changes_only_its_module(self):
        source, build = fake_tree(self.tmp, "b")
        before = self.keys(build, source)
        (source / "libobs" / "graphics.h").write_text("int g(void);\nint h(void);\n")
        after = self.keys(build, source)
        self.assertNotEqual(before["graphics"], after["graphics"])
        self.assertEqual(before["core"], after["core"])

    def test_launcher_and_probe_name_do_not_change_the_key(self):
        source, plain = fake_tree(self.tmp, "b1")
        _, probed = fake_tree(self.tmp, "b2", launcher="zccache", target_suffix="-keyprobe")
        self.assertEqual(self.keys(plain, source), self.keys(probed, source))

    def pch_tree(self):
        source, build = fake_tree(self.tmp, "b")
        header = source / "libobs" / "pch-only.h"
        header.write_text("#define PCH_VALUE 1\n")
        pch = source / "libobs" / "pch.h"
        pch.write_text('#include "pch-only.h"\n')
        database = build / "compile_commands.json"
        entries = json.loads(database.read_text())
        entries[1]["arguments"][1:1] = ["-fpch-preprocess", "-include", str(pch)]
        database.write_text(json.dumps(entries))
        return source, build, header, pch

    def compile_pch(self, source, build, pch):
        subprocess.run(
            [CC, f"-I{source}/libobs", f"-I{build}/config", "-O2", "-x", "c-header", str(pch), "-o", str(pch) + ".gch"],
            capture_output=True, text=True, check=True,
        )

    @unittest.skipUnless(GCC, "requires GCC PCH dependency behavior")
    def test_building_a_pch_does_not_change_the_key(self):
        source, build, _, pch = self.pch_tree()
        before = self.keys(build, source)
        self.compile_pch(source, build, pch)
        self.assertEqual(before, self.keys(build, source))

    @unittest.skipUnless(GCC, "requires GCC PCH dependency behavior")
    def test_a_built_pch_does_not_hide_header_edits(self):
        source, build, header, pch = self.pch_tree()
        self.compile_pch(source, build, pch)
        before = self.keys(build, source)
        header.write_text("#define PCH_VALUE 2\n")
        after = self.keys(build, source)
        self.assertNotEqual(before["graphics"], after["graphics"])
        self.assertEqual(before["core"], after["core"])

    @unittest.skipUnless(GCC, "requires GCC preprocessing flag")
    def test_pch_preprocessing_flag_does_not_change_the_key(self):
        source, build, _, _ = self.pch_tree()
        hosted = self.keys(build, source)
        database = build / "compile_commands.json"
        entries = json.loads(database.read_text())
        entries[1]["arguments"].remove("-fpch-preprocess")
        database.write_text(json.dumps(entries))
        self.assertEqual(hosted, self.keys(build, source))


MANIFESTS = {
    # libobs-rust -> obs-a (normal) -> obs-b (build, via the workspace);
    # obs-c is only a dev-dependency.
    "libobs-rust": '[package]\nname = "libobs-rust"\n[dependencies]\nobs-a = { path = "../obs-a" }\n',
    "obs-a": '[package]\nname = "obs-a"\n[build-dependencies]\nobs-b = { workspace = true }\n'
    '[dev-dependencies]\nobs-c = { path = "../obs-c" }\n',
    "obs-b": '[package]\nname = "obs-b"\n',
    "obs-c": '[package]\nname = "obs-c"\n',
}


class RustKeyTest(unittest.TestCase):
    """The Rust staticlib is one more cached module (#3265)."""

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp)
        self.source = self.tmp / "src"
        for name in ("libobs-rust", "obs-a", "obs-b", "obs-c"):
            (self.source / "rust" / name / "src").mkdir(parents=True)
            (self.source / "rust" / name / "src" / "lib.rs").write_text(f"// {name}\n")
            (self.source / "rust" / name / "tests").mkdir()
            (self.source / "rust" / name / "tests" / "t.rs").write_text("// test\n")
            (self.source / "rust" / name / "Cargo.toml").write_text(MANIFESTS[name])
        (self.source / "Cargo.toml").write_text('[workspace.dependencies]\nobs-b = { path = "rust/obs-b" }\n')
        (self.source / "Cargo.lock").write_text("lock 1\n")
        (self.source / "libobs").mkdir()
        (self.source / "libobs" / "obs-hotkeys.h").write_text("hotkeys\n")
        self.build = self.tmp / "build"
        self.build.mkdir()
        self.config = {"location": "/x/liblibobs_rust.a", "features": "gio", "target": "", "cc": "/usr/bin/cc"}
        self.write_config()
        self.crates = mods.linked_crate_dirs(self.source)

    def write_config(self):
        (self.build / mods.RUST_JSON).write_text(json.dumps(self.config))

    def key(self):
        return mods.rust_key(self.build, self.source, self.crates)

    def test_linked_crates_follow_normal_and_build_deps(self):
        self.assertEqual([c.name for c in self.crates], ["libobs-rust", "obs-a", "obs-b"])

    def test_inputs_change_the_key(self):
        base = self.key()
        self.assertEqual(base, self.key())
        for path in ("rust/obs-b/src/lib.rs", "Cargo.lock", "libobs/obs-hotkeys.h"):
            file = self.source / path
            old = file.read_text()
            file.write_text(old + "// edit\n")
            self.assertNotEqual(base, self.key(), path)
            file.write_text(old)
        self.config["features"] = ""
        self.write_config()
        self.assertNotEqual(base, self.key(), "features")

    def test_unlinked_crates_tests_and_paths_do_not(self):
        base = self.key()
        (self.source / "rust" / "obs-c" / "src" / "lib.rs").write_text("// edit\n")
        (self.source / "rust" / "obs-a" / "tests" / "t.rs").write_text("// edit\n")
        self.config["location"] = "/elsewhere/liblibobs_rust.a"
        self.config["cc"] = "/opt/bin/cc"
        self.write_config()
        self.assertEqual(base, self.key())

    def test_no_rust_config_means_no_key(self):
        (self.build / mods.RUST_JSON).unlink()
        self.assertIsNone(self.key())


class CmakeImportTest(unittest.TestCase):
    def test_a_hit_is_imported_not_compiled(self):
        text = (ROOT / "libobs" / "cmake" / "modules.cmake").read_text(encoding="utf-8")
        self.assertIn('include("${OBS_LIBOBS_MODULE_CACHE}/hits.cmake")', text)
        self.assertRegex(text, r"add_library\(\$\{_target\} STATIC IMPORTED\)")
        self.assertIn("EXCLUDE_FROM_ALL", text, "a hit's commands must stay visible to the key")

    def test_a_rust_hit_links_the_cached_archive(self):
        text = (ROOT / "libobs" / "cmake" / "rust.cmake").read_text(encoding="utf-8")
        self.assertIn("libobs-modcache-rust.json", text)
        self.assertIn("add_library(libobs_rust-cached STATIC IMPORTED GLOBAL)", text)
        self.assertIn("WHOLE_ARCHIVE,${_obs_rust_static}", text)


CREF_CMAKELISTS = """\
add_library(libobs-objects OBJECT build/libobs.core+.h.c core.h)
set_target_properties(libobs-objects PROPERTIES POSITION_INDEPENDENT_CODE TRUE)
target_include_directories(libobs-objects PUBLIC "${CMAKE_CURRENT_SOURCE_DIR}")
target_compile_definitions(libobs-objects PUBLIC IS_LIBOBS)
add_library(FakeFFmpeg::avutil INTERFACE IMPORTED)
set_target_properties(FakeFFmpeg::avutil PROPERTIES INTERFACE_INCLUDE_DIRECTORIES "${CMAKE_CURRENT_SOURCE_DIR}/deps")
target_link_libraries(libobs-objects PUBLIC FakeFFmpeg::avutil)
add_library(libobs SHARED plain.c)
add_library(libobs-c-reference SHARED plain.c)
target_sources(libobs-c-reference PRIVATE build/libobs.ported-fixture+.h.c)
target_compile_options(libobs-c-reference PRIVATE -DCREF_ONLY=1)
foreach(target libobs libobs-c-reference)
  target_link_libraries(${target} PRIVATE libobs-objects)
endforeach()
include("@MODULES@")
libobs_split_c_modules(libobs-c-reference)
libobs_split_modules(libobs libobs-c-reference)
"""


@unittest.skipUnless(CC and shutil.which("cmake") and shutil.which("ninja"), "needs cmake, ninja and a C compiler")
class CReferenceModuleTest(unittest.TestCase):
    """libobs-c-reference's ported groups are the `ported` module (#7261).

    Tier 2 recompiled all ~760 ported groups of the C reference on every
    hosted run: they compiled in libobs-c-reference itself, outside the
    module cache. A tiny CMake tree shaped like libobs checks that they now
    build as libobs-mod-ported, that an unchanged tree restores it (nothing
    compiled) and that an edit to an extracted source misses.
    """

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp)
        self.source = self.tmp / "src"
        libobs = self.source / "libobs"
        (libobs / "build" / "modules.d").mkdir(parents=True)
        for module in ("core", "ported"):
            shutil.copyfile(ROOT / "libobs" / "build" / "modules.d" / f"{module}.json",
                            libobs / "build" / "modules.d" / f"{module}.json")
        (self.source / "CMakeLists.txt").write_text(
            "cmake_minimum_required(VERSION 3.28)\nproject(cref C)\nadd_subdirectory(libobs)\n")
        (libobs / "CMakeLists.txt").write_text(
            CREF_CMAKELISTS.replace("@MODULES@", (ROOT / "libobs" / "cmake" / "modules.cmake").as_posix()))
        (libobs / "core.h").write_text("int core(void);\n")
        (libobs / "deps").mkdir()
        (libobs / "ported.h").write_text("int ported(void);\n")
        (libobs / "plain.c").write_text("int plain(void) { return 0; }\n")
        (libobs / "build" / "libobs.core+.h.c").write_text('#include "core.h"\nint core(void) { return 1; }\n')
        self.ported = libobs / "build" / "libobs.ported-fixture+.h.c"
        self.ported.write_text('#include "ported.h"\nint ported(void) { return CREF_ONLY; }\n')
        self.cache = self.tmp / "modcache"

    def cmake(self, build: Path, *args: str) -> None:
        done = subprocess.run(["cmake", "-S", str(self.source), "-B", str(build), "-G", "Ninja",
                               "-DCMAKE_EXPORT_COMPILE_COMMANDS=ON", *args], capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

    def build(self, build: Path) -> str:
        done = subprocess.run(["cmake", "--build", str(build), "-v"], capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        return done.stdout

    def test_ported_groups_are_a_cached_module(self):
        first = self.tmp / "b1"
        self.cmake(first)
        keys = mods.keys(first, self.source)
        self.assertIn("ported", keys, "the C reference's ported groups are outside the module cache")
        commands = json.loads((first / "compile_commands.json").read_text())
        ported = [e for e in commands if e["file"].endswith("libobs.ported-fixture+.h.c")]
        self.assertEqual(len(ported), 1)
        self.assertIn("libobs-mod-ported", ported[0]["output"])
        self.assertIn("-DCREF_ONLY=1", ported[0]["command"], "the module lost the C reference's compile options")
        # An imported dependency's headers stay system headers, as they are in
        # libobs-c-reference: MSVC builds with /WX, and FFmpeg's libavutil
        # headers warn (C4244) when included with /I instead of /external:I
        # (#7279).
        deps = (self.source / "libobs" / "deps").as_posix()
        self.assertIn(f"-isystem {deps}", ported[0]["command"],
                      "the module includes an imported target's headers as non-system")
        self.assertNotIn(f"-I{deps}", ported[0]["command"])
        self.build(first)
        self.assertEqual(sorted(mods.store(first, self.cache)), ["core", "ported"])

        # An unchanged tree in another build dir restores it: nothing compiles.
        second = self.tmp / "b2"
        self.cmake(second)
        hits, misses = mods.restore(second, self.cache)
        self.assertEqual((sorted(hits), misses), (["core", "ported"], []))
        self.cmake(second, f"-DOBS_LIBOBS_MODULE_CACHE={second / mods.HITS_DIR}")
        self.assertEqual(mods.keys(second, self.source), keys, "the probe target changed the key")
        log = self.build(second)
        self.assertNotIn("libobs.ported-fixture+.h.c", log, "a restored module compiled again")
        self.assertIn("libobs-modcache/ported.a", log, "the C reference does not link the restored module")

        # An edit to an extracted source misses only its module.
        (self.source / "libobs" / "ported.h").write_text("int ported(void);\nint extracted(void);\n")
        third = self.tmp / "b3"
        self.cmake(third)
        hits, misses = mods.restore(third, self.cache)
        self.assertEqual((hits, misses), (["core"], ["ported"]))


if __name__ == "__main__":
    unittest.main()
