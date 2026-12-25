#!/usr/bin/env -S uv run --script
"""Verify Fedora RPM packaging, CPack RPM config, preset, and helper script.

    uv run --no-project ci/test_rpm_packaging.py
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RPM_VERSION_HELPER = ROOT / "cmake/linux/rpm-version.cmake"
CPACK_CONFIG = ROOT / "cmake/linux/cpackconfig.cmake"
DEFAULTS_CMAKE = ROOT / "cmake/linux/defaults.cmake"
PRESETS = ROOT / "CMakePresets.json"
FEDORA_SCRIPT = ROOT / "build-aux/fedora/install-fedora.sh"
TEST_RPM_SCRIPT = ROOT / "build-aux/fedora/test-rpm.py"
APP_ID = "io.github.obs_rust.OBSStudioRust"

_spec = importlib.util.spec_from_file_location("app_identity_check", ROOT / "ci/app_identity_check.py")
assert _spec is not None and _spec.loader is not None
app_identity = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(app_identity)


def _load_test_rpm_module():
    spec = importlib.util.spec_from_file_location("fedora_test_rpm", TEST_RPM_SCRIPT)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _eval_rpm_version(release: str) -> str:
    with tempfile.TemporaryDirectory(prefix="obs-rpm-ver-") as td:
        driver = Path(td) / "probe.cmake"
        driver.write_text(
            f'include("{RPM_VERSION_HELPER.as_posix()}")\n'
            f'set(OBS_RUST_RELEASE_VERSION "{release}")\n'
            "obs_rpm_version(version epoch)\n"
            'message(STATUS "RPM=${epoch}:${version}")\n',
            encoding="utf-8",
        )
        res = subprocess.run(["cmake", "-P", str(driver)], capture_output=True, text=True)
    out = res.stdout + res.stderr
    if res.returncode != 0:
        raise AssertionError(out)
    line = next(l for l in out.splitlines() if "RPM=" in l)
    return line.split("RPM=", 1)[1].strip()


def _rpm_vercmp(a: str, b: str) -> int:
    """Compare two RPM EVR strings using rpm's built-in Lua comparator when present."""
    if shutil.which("rpm"):
        expr = f"%{{lua:print(rpm.vercmp('{a}', '{b}'))}}"
        res = subprocess.run(["rpm", "--eval", expr], capture_output=True, text=True, check=True)
        return int(res.stdout.strip())
    raise unittest.SkipTest("rpm is unavailable")


def _configure_cpack_vars(*, rust: bool, release_ver: str = "") -> dict[str, str]:
    with tempfile.TemporaryDirectory(prefix="obs-rpm-cfg-") as td:
        root = Path(td)
        defaults = DEFAULTS_CMAKE.read_text(encoding="utf-8").split("include(cpackconfig)", 1)[0]
        packaging = (
            CPACK_CONFIG.read_text(encoding="utf-8")
            .split("include(CPack)", 1)[0]
            .replace("include_guard(GLOBAL)", "")
        )
        release_line = f'set(OBS_RUST_RELEASE_VERSION "{release_ver}")\n' if release_ver else ""
        (root / "CMakeLists.txt").write_text(
            "cmake_minimum_required(VERSION 3.28)\n"
            "project(rpm_cfg LANGUAGES C)\n"
            "set(OS_LINUX TRUE)\n"
            'set(CMAKE_INSTALL_PREFIX "/usr")\n'
            'set(CMAKE_INSTALL_LIBDIR "lib64")\n'
            'set(OBS_VERSION "33.0.0-beta6-100-gabcdef")\n'
            "set(OBS_VERSION_MAJOR 33)\nset(OBS_VERSION_MINOR 0)\nset(OBS_VERSION_PATCH 0)\n"
            'set(OBS_COMPANY_NAME "OBS Project")\n'
            'set(OBS_WEBSITE "https://obsproject.com")\n'
            'set(OBS_COMMENTS "OBS Studio")\n'
            f"set(ENABLE_RUST_LIBOBS {'ON' if rust else 'OFF'})\n"
            f'list(APPEND CMAKE_MODULE_PATH "{ROOT.as_posix()}/cmake/common" "{ROOT.as_posix()}/cmake/linux")\n'
            f'include("{ROOT.as_posix()}/cmake/common/app-identity.cmake")\n'
            + release_line
            + defaults
            + "\n"
            + packaging
            + "\nfile(WRITE \"${CMAKE_BINARY_DIR}/vars.json\" \""
            '{\\n'
            '  \\"generator\\": \\"${CPACK_GENERATOR}\\",\\n'
            '  \\"name\\": \\"${CPACK_PACKAGE_NAME}\\",\\n'
            '  \\"version\\": \\"${CPACK_RPM_PACKAGE_VERSION}\\",\\n'
            '  \\"epoch\\": \\"${CPACK_RPM_PACKAGE_EPOCH}\\",\\n'
            '  \\"license\\": \\"${CPACK_RPM_PACKAGE_LICENSE}\\",\\n'
            '  \\"vendor\\": \\"${CPACK_RPM_PACKAGE_VENDOR}\\",\\n'
            '  \\"url\\": \\"${CPACK_RPM_PACKAGE_URL}\\",\\n'
            '  \\"recommends\\": \\"${CPACK_RPM_PACKAGE_RECOMMENDS}\\",\\n'
            '  \\"suggests\\": \\"${CPACK_RPM_PACKAGE_SUGGESTS}\\",\\n'
            '  \\"omit\\": \\"${CPACK_RPM_EXCLUDE_FROM_AUTO_FILELIST_ADDITION}\\",\\n'
            '  \\"spec_define\\": \\"${CPACK_RPM_SPEC_MORE_DEFINE}\\"\\n'
            '}")\n',
            encoding="utf-8",
        )
        build = root / "build"
        subprocess.run(["cmake", "-S", str(root), "-B", str(build)], check=True, capture_output=True, text=True)
        raw = (build / "vars.json").read_text(encoding="utf-8")
        raw = raw.replace("\n", "\\n")
        # Restore structural newlines around JSON keys/braces while keeping spec_define escaped.
        return {
            m.group(1): m.group(2).replace("\\n", "\n")
            for m in re.finditer(r'"([a-z_]+)": "([^"]*)"', raw)
        }


class RpmVersionTest(unittest.TestCase):
    def test_release_version_uses_tilde_and_epoch_one(self) -> None:
        self.assertTrue(RPM_VERSION_HELPER.is_file())
        day1 = _eval_rpm_version("0.1.0-beta.20261023")
        day2 = _eval_rpm_version("0.1.0-beta.20261024")
        final = _eval_rpm_version("0.1.0")
        self.assertEqual(day1, "1:0.1.0~beta.20261023")
        self.assertEqual(final, "1:0.1.0")
        if shutil.which("rpm"):
            old = "0:33.0.0~beta6~1902~g582a4c3ed"
            chain = [old, day1, day2, final]
            for older, newer in zip(chain, chain[1:]):
                self.assertLess(_rpm_vercmp(older, newer), 0, f"{older} -> {newer} is a downgrade")

    def test_cpack_wires_rpm_version_helper(self) -> None:
        text = CPACK_CONFIG.read_text(encoding="utf-8")
        self.assertIn("include(rpm-version)", text)
        self.assertIn("obs_rpm_version(CPACK_RPM_PACKAGE_VERSION CPACK_RPM_PACKAGE_EPOCH)", text)


class RpmCpackConfigTest(unittest.TestCase):
    def test_rust_rpm_metadata_and_library_isolation(self) -> None:
        vals = _configure_cpack_vars(rust=True, release_ver="1.1.0-beta.20261220")
        self.assertEqual(vals["generator"], "DEB")
        self.assertEqual(vals["name"], "obs-studio-rust")
        self.assertEqual(vals["version"], "1.1.0~beta.20261220")
        self.assertEqual(vals["epoch"], "1")
        self.assertEqual(vals["license"], "GPL-2.0-or-later")
        self.assertEqual(vals["vendor"], "obs-rust")
        self.assertEqual(vals["url"], "https://github.com/obs-rust/obs-studio")
        app_identity.check_rpm_recommends(vals["recommends"])
        self.assertIn("v4l2loopback", vals["suggests"])
        self.assertIn("/usr/share/applications", vals["omit"])
        self.assertIn("/usr/share/metainfo", vals["omit"])
        self.assertIn("__provides_exclude_from", vals["spec_define"])
        self.assertIn("obs-studio-rust", vals["spec_define"])
        self.assertIn("__requires_exclude", vals["spec_define"])

    def test_git_describe_version_sanitizes_hyphens(self) -> None:
        vals = _configure_cpack_vars(rust=True)
        self.assertNotIn("-", vals["version"])
        self.assertEqual(vals["version"], "33.0.0~beta6~100~gabcdef")
        self.assertEqual(vals["epoch"], "")

    def test_upstream_brand_keeps_upstream_vendor_and_url(self) -> None:
        vals = _configure_cpack_vars(rust=False)
        self.assertEqual(vals["name"], "obs-studio")
        self.assertEqual(vals["vendor"], "OBS Project")
        self.assertEqual(vals["url"], "https://obsproject.com")


class RpmIdentityHelpersTest(unittest.TestCase):
    def test_recommends_validation(self) -> None:
        app_identity.check_rpm_recommends(
            "xdg-utils\nxdg-desktop-portal\n(xdg-desktop-portal-gtk or xdg-desktop-portal-gnome or xdg-desktop-portal-kde)\n"
        )
        for bad in ("", "xdg-utils", "xdg-utils, xdg-desktop-portal"):
            with self.subTest(bad=bad), self.assertRaises(RuntimeError):
                app_identity.check_rpm_recommends(bad)

    def test_library_isolation_rejects_leaked_private_libobs(self) -> None:
        app_identity.check_rpm_library_isolation(
            "obs-studio-rust = 1:1.1.0-1.fc45\n",
            "libQt6Core.so.6()(64bit)\n",
        )
        with self.assertRaises(RuntimeError):
            app_identity.check_rpm_library_isolation("libobs.so.0()(64bit)\n", "")
        with self.assertRaises(RuntimeError):
            app_identity.check_rpm_library_isolation("", "libobs-frontend-api.so.0()(64bit)\n")

    def test_commands_must_be_branded(self) -> None:
        app_identity.check_rpm_commands(["obs-studio-rust-gui", "obs-studio-rust-ffmpeg-mux"])
        with self.assertRaises(RuntimeError):
            app_identity.check_rpm_commands(["obs", "obs-studio-rust-gui"])


class RpmEndToEndRoundTripTest(unittest.TestCase):
    def test_cpack_rpm_builds_and_passes_identity_check(self) -> None:
        for tool in ("cmake", "cpack", "rpmbuild", "rpm", "rpm2cpio", "cpio"):
            if not shutil.which(tool):
                self.skipTest(f"{tool} is unavailable")
        with tempfile.TemporaryDirectory(prefix="obs-rpm-e2e-") as td:
            root = Path(td)
            self._write_stub_project(root)
            build = root / "build"
            out = root / "out"
            cfg = subprocess.run(["cmake", "-S", str(root), "-B", str(build)], capture_output=True, text=True)
            self.assertEqual(cfg.returncode, 0, cfg.stdout + cfg.stderr)
            pkg = subprocess.run(
                ["cpack", "--config", str(build / "CPackConfig.cmake"), "-G", "RPM", "-B", str(out)],
                capture_output=True,
                text=True,
            )
            self.assertEqual(pkg.returncode, 0, pkg.stdout + pkg.stderr)
            rpms = list(out.glob("obs-studio-rust-*.rpm"))
            self.assertEqual(len(rpms), 1, f"expected 1 RPM in {out}, got {rpms}")
            app_identity._verify_rpm(rpms[0])

    def _write_stub_project(self, root: Path, release_ver: str = "1.1.0") -> None:
        (root / "frontend/data/license").mkdir(parents=True)
        (root / "frontend/data/license/gplv2.txt").write_text("GPLv2\n", encoding="utf-8")
        (root / "stub_gui").write_text("#!/bin/sh\necho stub\n", encoding="utf-8")
        (root / "stub_lib").write_text("stub", encoding="utf-8")
        (root / f"{APP_ID}.desktop").write_text(
            "[Desktop Entry]\n"
            "Name=OBS-Studio-Rust\n"
            "Exec=obs-studio-rust-gui\n"
            f"Icon={APP_ID}\n"
            "StartupWMClass=obs-studio-rust-gui\n",
            encoding="utf-8",
        )
        (root / f"{APP_ID}.metainfo.xml").write_text(
            '<?xml version="1.0" encoding="UTF-8"?>\n'
            "<component type=\"desktop-application\">\n"
            f"  <id>{APP_ID}</id>\n"
            f"  <launchable type=\"desktop-id\">{APP_ID}.desktop</launchable>\n"
            '  <url type="homepage">https://github.com/obs-rust/obs-studio</url>\n'
            '  <url type="bugtracker">https://github.com/obs-rust/obs-studio/issues</url>\n'
            '  <url type="vcs-browser">https://github.com/obs-rust/obs-studio</url>\n'
            "</component>\n",
            encoding="utf-8",
        )
        defaults_body = DEFAULTS_CMAKE.read_text(encoding="utf-8").split("include(ecmconfig)", 1)[0]
        (root / "CMakeLists.txt").write_text(
            "cmake_minimum_required(VERSION 3.28)\n"
            "project(obs_rpm_stub LANGUAGES C)\n"
            "set(OS_LINUX TRUE)\n"
            'set(CMAKE_INSTALL_PREFIX "/usr")\n'
            'set(CMAKE_INSTALL_LIBDIR "lib64")\n'
            'set(OBS_VERSION "33.0.0")\n'
            "set(OBS_VERSION_CANONICAL 33.0.0)\n"
            "set(OBS_VERSION_MAJOR 33)\nset(OBS_VERSION_MINOR 0)\nset(OBS_VERSION_PATCH 0)\n"
            'set(OBS_COMPANY_NAME "OBS Project")\n'
            'set(OBS_WEBSITE "https://obsproject.com")\n'
            'set(OBS_COMMENTS "OBS-Studio-Rust")\n'
            "set(ENABLE_RUST_LIBOBS ON)\n"
            f'set(OBS_RUST_RELEASE_VERSION "{release_ver}")\n'
            'set(CPACK_GENERATOR "RPM")\n'
            f'list(APPEND CMAKE_MODULE_PATH "{ROOT.as_posix()}/cmake/common" "{ROOT.as_posix()}/cmake/linux")\n'
            f'include("{ROOT.as_posix()}/cmake/common/app-identity.cmake")\n'
            + defaults_body
            + "\n"
            'install(PROGRAMS "${CMAKE_CURRENT_SOURCE_DIR}/stub_gui" DESTINATION "${OBS_EXECUTABLE_DESTINATION}" RENAME "${OBS_UNIX_GUI_NAME}")\n'
            'install(FILES "${CMAKE_CURRENT_SOURCE_DIR}/stub_lib" DESTINATION "${OBS_LIBRARY_DESTINATION}" RENAME "libobs.so.0")\n'
            'install(FILES "${CMAKE_CURRENT_SOURCE_DIR}/stub_lib" DESTINATION "${OBS_DATA_DESTINATION}/obs-studio" RENAME "locale.ini")\n'
            f'install(FILES "${{CMAKE_CURRENT_SOURCE_DIR}}/{APP_ID}.desktop" DESTINATION "${{CMAKE_INSTALL_DATAROOTDIR}}/applications")\n'
            f'install(FILES "${{CMAKE_CURRENT_SOURCE_DIR}}/{APP_ID}.metainfo.xml" DESTINATION "${{CMAKE_INSTALL_DATAROOTDIR}}/metainfo")\n',
            encoding="utf-8",
        )


class FedoraPresetAndScriptTest(unittest.TestCase):
    def test_fedora_cmake_preset(self) -> None:
        data = json.loads(PRESETS.read_text(encoding="utf-8"))
        configure = {p["name"]: p for p in data["configurePresets"]}
        self.assertIn("fedora", configure)
        preset = configure["fedora"]
        self.assertEqual(preset["binaryDir"], "${sourceDir}/build_fedora")
        self.assertEqual(preset["cacheVariables"]["CPACK_GENERATOR"], "RPM")
        self.assertEqual(preset["cacheVariables"]["CMAKE_INSTALL_PREFIX"], "/usr")
        build = {p["name"]: p for p in data["buildPresets"]}
        self.assertIn("fedora", build)
        self.assertEqual(build["fedora"]["configurePreset"], "fedora")

    def test_fedora_installer_script_hygiene_and_dry_run(self) -> None:
        self.assertTrue(FEDORA_SCRIPT.is_file())
        raw = FEDORA_SCRIPT.read_bytes()
        self.assertTrue(raw.startswith(b"#!/bin/sh\n"))
        self.assertNotIn(b"\r", raw)
        syntax = subprocess.run(["sh", "-n", str(FEDORA_SCRIPT)], capture_output=True, text=True)
        self.assertEqual(syntax.returncode, 0, syntax.stderr)
        dry = subprocess.run(
            ["sh", str(FEDORA_SCRIPT), "--dry-run", "--no-deps", "--package-only", "--version", "1.1.0-beta.20261220"],
            capture_output=True,
            text=True,
        )
        self.assertEqual(dry.returncode, 0, dry.stdout + dry.stderr)
        self.assertIn("--preset fedora", dry.stdout)
        self.assertIn("-DOBS_RUST_VERSION=1.1.0-beta.20261220", dry.stdout)
        self.assertIn("-G RPM", dry.stdout)

    def _shim_git(self, bin_dir: Path) -> None:
        """A `git` for install-fedora.sh that leaves out `submodule update`, which would clone into this checkout."""
        shim = bin_dir / "git"
        shim.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
        shim.chmod(0o755)

    def _make_fake_toolchain(self, bin_dir: Path) -> dict[str, str]:
        bin_dir.mkdir(parents=True, exist_ok=True)
        for tool in ("cmake", "ninja", "rpmbuild"):
            shim = bin_dir / tool
            shim.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            shim.chmod(0o755)
        env = os.environ.copy()
        env["PATH"] = f"{bin_dir}:{env.get('PATH', '')}"
        return env

    def test_clean_rejects_unrelated_directory_and_preserves_sentinel(self) -> None:
        with tempfile.TemporaryDirectory(prefix="obs-clean-guard-") as td:
            root = Path(td)
            unrelated = root / "unrelated"
            unrelated.mkdir()
            sentinel = unrelated / "sentinel.txt"
            sentinel.write_text("must survive\n", encoding="utf-8")
            env = self._make_fake_toolchain(root / "bin")

            res = subprocess.run(
                [
                    "sh",
                    str(FEDORA_SCRIPT),
                    "--no-deps",
                    "--package-only",
                    "--clean",
                    "--build-dir",
                    str(unrelated),
                ],
                capture_output=True,
                text=True,
                env=env,
            )
            self.assertNotEqual(res.returncode, 0, "unrelated dir must be rejected by --clean")
            self.assertIn("refuses to remove", res.stderr)
            self.assertTrue(sentinel.is_file(), "unrelated sentinel must survive rejected --clean")

    def test_clean_rejects_source_tree_and_foreign_cmake_cache(self) -> None:
        with tempfile.TemporaryDirectory(prefix="obs-clean-foreign-") as td:
            root = Path(td)
            env = self._make_fake_toolchain(root / "bin")

            res_repo = subprocess.run(
                [
                    "sh",
                    str(FEDORA_SCRIPT),
                    "--no-deps",
                    "--package-only",
                    "--dry-run",
                    "--clean",
                    "--build-dir",
                    str(ROOT),
                ],
                capture_output=True,
                text=True,
                env=env,
            )
            self.assertNotEqual(res_repo.returncode, 0)
            self.assertIn("refuses to remove", res_repo.stderr)

            fake_src = root / "fake-source-tree"
            fake_src.mkdir()
            (fake_src / ".git").mkdir()
            (fake_src / "CMakeLists.txt").write_text("cmake_minimum_required(VERSION 3.28)\n", encoding="utf-8")
            (fake_src / "CMakeCache.txt").write_text(
                f"CMAKE_HOME_DIRECTORY:INTERNAL={ROOT.resolve()}\n",
                encoding="utf-8",
            )
            src_sentinel = fake_src / "sentinel.txt"
            src_sentinel.write_text("must survive\n", encoding="utf-8")
            res_fake_src = subprocess.run(
                [
                    "sh",
                    str(FEDORA_SCRIPT),
                    "--no-deps",
                    "--package-only",
                    "--clean",
                    "--build-dir",
                    str(fake_src),
                ],
                capture_output=True,
                text=True,
                env=env,
            )
            self.assertNotEqual(res_fake_src.returncode, 0)
            self.assertIn("refuses to remove", res_fake_src.stderr)
            self.assertTrue(src_sentinel.is_file())

            other_src = root / "other-project"
            other_src.mkdir()
            foreign_build = root / "foreign-build"
            foreign_build.mkdir()
            (foreign_build / "CMakeCache.txt").write_text(
                f"CMAKE_HOME_DIRECTORY:INTERNAL={other_src}\n",
                encoding="utf-8",
            )
            sentinel = foreign_build / "sentinel.txt"
            sentinel.write_text("must survive\n", encoding="utf-8")

            res_foreign = subprocess.run(
                [
                    "sh",
                    str(FEDORA_SCRIPT),
                    "--no-deps",
                    "--package-only",
                    "--clean",
                    "--build-dir",
                    str(foreign_build),
                ],
                capture_output=True,
                text=True,
                env=env,
            )
            self.assertNotEqual(res_foreign.returncode, 0)
            self.assertIn("refuses to remove", res_foreign.stderr)
            self.assertTrue(sentinel.is_file())

    def test_installer_runs_leave_the_checkouts_submodules_alone(self) -> None:
        """The self-tests run side by side, and others read the submodules: no case may clone them (#7914)."""
        with tempfile.TemporaryDirectory(prefix="obs-rpm-checkout-") as td:
            checkout = Path(td) / "checkout"
            for part in ("ci", "build-aux/fedora", "cmake"):
                shutil.copytree(ROOT / part, checkout / part, ignore=shutil.ignore_patterns("__pycache__"))
            version = "rust/libobs-rust/Cargo.toml"
            (checkout / version).parent.mkdir(parents=True)
            for file in (version, PRESETS.name):
                shutil.copy2(ROOT / file, checkout / file)
            (checkout / ".git").mkdir()  # a checkout without its submodules, as in the Checks job
            log = Path(td) / "git.log"
            fake_bin = Path(td) / "bin"
            fake_bin.mkdir()
            git = fake_bin / "git"
            git.write_text(f'#!/bin/sh\nprintf "%s\\n" "$*" >> "{log}"\n', encoding="utf-8")
            git.chmod(0o755)
            res = subprocess.run(
                [sys.executable, "-m", "unittest", "discover", "-s", "ci", "-p", Path(__file__).name]
                + ["-k", "test_clean_", "-k", "test_staging_", "-k", "dry_run"],
                cwd=checkout,
                env={**os.environ, "PATH": f"{fake_bin}:{os.environ.get('PATH', '')}"},
                capture_output=True,
                text=True,
            )
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertNotIn("Ran 0 tests", res.stderr)
            calls = log.read_text(encoding="utf-8") if log.exists() else ""
            self.assertNotIn("submodule", calls)

    def test_clean_allows_verified_obs_build_directory(self) -> None:
        with tempfile.TemporaryDirectory(prefix="obs-clean-valid-") as td:
            root = Path(td)
            valid_build = root / "build_fedora"
            valid_build.mkdir()
            (valid_build / "CMakeCache.txt").write_text(
                f"CMAKE_HOME_DIRECTORY:INTERNAL={ROOT.resolve()}\n",
                encoding="utf-8",
            )
            marker = valid_build / "old-artifact.o"
            marker.write_text("stale", encoding="utf-8")
            # Fail cmake right after --clean runs so we prove --clean actually removed valid_build.
            fake_bin = root / "bin"
            fake_bin.mkdir()
            for tool in ("ninja", "rpmbuild"):
                shim = fake_bin / tool
                shim.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
                shim.chmod(0o755)
            cmake_shim = fake_bin / "cmake"
            cmake_shim.write_text("#!/bin/sh\nexit 42\n", encoding="utf-8")
            cmake_shim.chmod(0o755)
            self._shim_git(fake_bin)
            env = os.environ.copy()
            env["PATH"] = f"{fake_bin}:{env.get('PATH', '')}"

            res = subprocess.run(
                [
                    "sh",
                    str(FEDORA_SCRIPT),
                    "--no-deps",
                    "--package-only",
                    "--clean",
                    "--build-dir",
                    str(valid_build),
                ],
                capture_output=True,
                text=True,
                env=env,
            )
            self.assertEqual(res.returncode, 42, res.stdout + res.stderr)
            self.assertFalse(valid_build.exists(), "verified OBS build directory must be cleaned")

    def test_staging_ignores_stale_lexically_newer_rpm_in_out_dir(self) -> None:
        for tool in ("cmake", "cpack", "rpmbuild", "rpm", "rpm2cpio", "cpio", "sha256sum"):
            if not shutil.which(tool):
                self.skipTest(f"{tool} is unavailable")
        with tempfile.TemporaryDirectory(prefix="obs-rpm-stale-") as td:
            root = Path(td)
            stub_src = root / "stub_src"
            stub_src.mkdir()
            RpmEndToEndRoundTripTest()._write_stub_project(stub_src, release_ver="1.10.0")
            # Configure the real stub CMake project for version 1.10.0 so CPack builds a real 1.10.0 RPM.
            build_dir = root / "build_fedora"
            cfg = subprocess.run(
                ["cmake", "-S", str(stub_src), "-B", str(build_dir)],
                capture_output=True,
                text=True,
            )
            self.assertEqual(cfg.returncode, 0, cfg.stdout + cfg.stderr)

            # Pre-populate out_dir with a stale 1.9.0 RPM that sorts *after* 1.10.0 lexically.
            out_dir = root / "out"
            out_dir.mkdir()
            stale = out_dir / "obs-studio-rust-1.9.0-1.fc45.x86_64.rpm"
            stale.write_bytes(b"stale-1.9.0-rpm")

            # Shim cmake, ninja, sudo, and dnf so install-fedora.sh runs REAL cpack + rpm -qp + app_identity_check.
            fake_bin = root / "bin"
            fake_bin.mkdir()
            dnf_log = root / "dnf.log"
            (fake_bin / "cmake").write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            (fake_bin / "ninja").write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            (fake_bin / "sudo").write_text('#!/bin/sh\nexec "$@"\n', encoding="utf-8")
            (fake_bin / "dnf").write_text(f'#!/bin/sh\nprintf "%s\\n" "$*" >> "{dnf_log}"\n', encoding="utf-8")
            for shim in ("cmake", "ninja", "sudo", "dnf"):
                (fake_bin / shim).chmod(0o755)
            self._shim_git(fake_bin)

            env = os.environ.copy()
            env["PATH"] = f"{fake_bin}:{env.get('PATH', '')}"
            res = subprocess.run(
                [
                    "sh",
                    str(FEDORA_SCRIPT),
                    "--no-deps",
                    "--version",
                    "1.10.0",
                    "--build-dir",
                    str(build_dir),
                    "--out-dir",
                    str(out_dir),
                ],
                capture_output=True,
                text=True,
                env=env,
            )
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)

            built_rpms = list(out_dir.glob("obs-studio-rust-1.10.0-*.rpm"))
            self.assertEqual(len(built_rpms), 1, f"expected 1.10.0 RPM in {list(out_dir.iterdir())}")
            built_rpm = built_rpms[0]
            sha_file = Path(f"{built_rpm}.sha256")
            self.assertTrue(sha_file.is_file(), f"missing checksum for {built_rpm.name}")
            expected_sha = hashlib.sha256(built_rpm.read_bytes()).hexdigest()
            self.assertIn(expected_sha, sha_file.read_text(encoding="utf-8"))
            self.assertFalse(Path(f"{stale}.sha256").exists(), "stale 1.9.0 RPM must not be checksummed")

            dnf_cmd = dnf_log.read_text(encoding="utf-8")
            self.assertIn(str(built_rpm), dnf_cmd)
            self.assertNotIn("1.9.0", dnf_cmd)


class InstalledRpmSavedProfileTest(unittest.TestCase):
    def test_saved_profile_fixture_and_log_verifier(self) -> None:
        self.assertTrue(TEST_RPM_SCRIPT.is_file())
        mod = _load_test_rpm_module()
        with tempfile.TemporaryDirectory(prefix="obs-rpm-fixture-") as td:
            root = Path(td)
            obs_dir = mod.write_saved_profile_fixture(root / "cfg", root / "rec")
            scene = json.loads((obs_dir / "basic/scenes/FedoraRpmTest.json").read_text(encoding="utf-8"))
            ids = {s["id"] for s in scene["sources"]}
            self.assertTrue(
                {"pipewire-screen-capture-source", "pipewire-camera-source", "pulse_input_capture"}.issubset(ids)
            )

        good_log = (
            "18:32:13.838: OBS-Studio-Rust 1.1.0 (based on OBS 33.0.0)\n"
            "18:32:15.174:   Loaded Modules:\n"
            "18:32:15.174:     obs-x264.so\n"
            "18:32:15.174:     obs-ffmpeg.so\n"
            "18:32:15.174:     linux-pulseaudio.so\n"
            "18:32:15.174:     linux-pipewire.so\n"
            "18:32:15.255: Switched to scene 'Scene'\n"
            "18:32:15.255: Loaded scenes:\n"
            "18:32:15.255: - scene 'Scene':\n"
            "18:32:15.255:     - source: 'Screen' (pipewire-screen-capture-source)\n"
            "18:32:15.255:     - source: 'Camera' (pipewire-camera-source)\n"
            "18:32:15.255:     - source: 'Mic' (pulse_input_capture)\n"
        )
        mod.verify_saved_profile_log(good_log)

        for drop in ("pipewire-screen-capture-source", "pipewire-camera-source", "pulse_input_capture"):
            with self.subTest(drop=drop), self.assertRaises(RuntimeError):
                mod.verify_saved_profile_log(good_log.replace(drop, "removed"))

        mod.verify_private_libobs_mapped("7f0000-7f1000 r-xp 0000 00:00 1 /usr/lib64/obs-studio-rust/libobs.so.0\n")
        with self.assertRaises(RuntimeError):
            mod.verify_private_libobs_mapped("7f0000-7f1000 r-xp 0000 00:00 1 /usr/lib64/libobs.so.0\n")

    def test_installed_rpm_restores_saved_profile_sources(self) -> None:
        require = os.environ.get("OBS_REQUIRE_INSTALLED_RPM_TEST") == "1"
        has_rpm = bool(
            shutil.which("rpm")
            and Path("/usr/bin/obs-studio-rust-gui").is_file()
            and subprocess.run(["rpm", "-q", "obs-studio-rust"], capture_output=True).returncode == 0
        )
        has_display = bool(os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY") or shutil.which("xvfb-run"))
        if not (has_rpm and has_display):
            if require:
                self.fail("OBS_REQUIRE_INSTALLED_RPM_TEST=1 set, but obs-studio-rust RPM or display is unavailable")
            self.skipTest("installed obs-studio-rust RPM or display is unavailable on this host")
        mod = _load_test_rpm_module()
        result = mod.run_saved_profile_test()
        self.assertTrue(result["package"].startswith("obs-studio-rust-"))
        self.assertIn("OBSBasic::OBSInit:", result["init_line"])


if __name__ == "__main__":
    unittest.main()
