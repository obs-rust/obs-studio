#!/usr/bin/env -S uv run --script
"""Unit tests for test/cmocka/windows_dead_seam_guard.py (#5975)."""

from __future__ import annotations

import contextlib
import importlib.util
import io
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "test/cmocka/windows_dead_seam_guard.py"

_SPEC = importlib.util.spec_from_file_location("windows_dead_seam_guard", SCRIPT)
guard = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(guard)


class WindowsDeadSeamGuardTest(unittest.TestCase):
    @staticmethod
    def _archive(*members: bytes) -> bytes:
        out = bytearray(b"!<arch>\n")
        for index, body in enumerate(members):
            out += guard._ar_header(f"m{index}.obj/".encode(), len(body))
            out += body
            if len(out) % 2:
                out += b"\n"
        return bytes(out)

    def test_ltcg_and_bitcode_members_fail_generation_instead_of_hiding_seams(self):
        # An MSVC /GL member is an anonymous object (Sig1=0, Sig2=0xFFFF,
        # Version>=1) with no COFF symbol table. The guard used to skip it, so
        # its undefined seams got no stub and every guarded Windows Tier 2 link
        # failed with LNK2001 once RelWithDebInfo IPO reached windows-ci-x64.
        ltcg = struct.pack("<HHHHI", 0, 0xFFFF, 1, 0x8664, 0) + bytes(range(16)) + bytes(28)
        bitcode = b"BC\xc0\xde" + bytes(40)
        for opaque in (ltcg, bitcode):
            with tempfile.TemporaryDirectory() as directory:
                archive = Path(directory) / "support.lib"
                archive.write_bytes(self._archive(opaque))
                with self.assertRaisesRegex(ValueError, "link-time"):
                    guard.scan_archives_undefined_seams([archive])

    def test_import_members_are_still_accepted(self):
        import_member = struct.pack("<HHHHIIHH", 0, 0xFFFF, 0, 0x8664, 0, 4, 0, 0) + b"f\0x.dll\0"
        with tempfile.TemporaryDirectory() as directory:
            archive = Path(directory) / "support.lib"
            archive.write_bytes(self._archive(import_member))
            self.assertEqual(guard.scan_archives_undefined_seams([archive]), (0x8664, []))

    def test_guarded_msvc_links_and_windows_tier2_build_without_ipo(self):
        cmake = (ROOT / "test/cmocka/rust-static-link-support.cmake").read_text(encoding="utf-8")
        msvc = cmake.split("  if(_obs_real_msvc)\n    # The public util/c99defs.h", 1)[1].split("\n  elseif(", 1)[0]
        self.assertIn("foreach(lib IN LISTS _obs_all_static_libs _obs_consumers)", msvc)
        for config in ("", "_RELEASE", "_RELWITHDEBINFO", "_MINSIZEREL"):
            self.assertIn(f"INTERPROCEDURAL_OPTIMIZATION{config} OFF", msvc)
        ps1 = (ROOT / "rust/tools/tier2-validate/validate.ps1").read_text(encoding="utf-8")
        configure = ps1.split("cmake --preset windows-ci-x64", 1)[1].split("if ($LASTEXITCODE", 1)[0]
        self.assertIn("-DOBS_RELWITHDEBINFO_IPO=OFF", configure)
        sh = (ROOT / "rust/tools/tier2-validate/validate.sh").read_text(encoding="utf-8")
        configure = sh.split("cmake --preset macos-ci", 1)[1].split(">", 1)[0]
        self.assertIn("-DOBS_RELWITHDEBINFO_IPO=OFF", configure)

    def test_filter_keeps_obs_seams_and_excludes_crt_win32_and_external_deps(self):
        for kept in (
            "obs_audio_monitoring_device_output_flags",
            "gs_effect_destroy",
            "blog",
            "bcrash",
            "find_encoder",
            "get_module_extension",
            "video_output_get_info",
            "transition_valid",
        ):
            self.assertTrue(guard.is_guardable_seam_symbol(kept), kept)

        for excluded in (
            "",
            "__imp_CreateFileW",
            "__chkstk",
            "_aligned_free",
            "??_7type_info@@6B@",
            "CloseHandle",
            "RaiseException",
            "malloc",
            "memcpy",
            "snprintf",
            "sinf",
            "json_object",
            "av_free",
            "swr_convert",
            "pthread_mutex_lock",
            "caption_frame_init",
        ):
            self.assertFalse(guard.is_guardable_seam_symbol(excluded), excluded)

    @unittest.skipUnless(
        shutil.which("clang") and shutil.which("lld-link") and shutil.which("llvm-lib"),
        "requires clang, lld-link, and llvm-lib",
    )
    def test_dead_comdat_seam_is_stripped_and_live_unresolved_seam_fails_verify(self):
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            (work / "rust_archive.c").write_text(
                "extern void obs_missing_dead_fn(void);\n"
                "extern int obs_missing_dead_data;\n"
                "extern int obs_real_seam(void);\n"
                "int obs_alive_entry(void) { return obs_real_seam(); }\n"
                "int obs_dead_sibling(void) { obs_missing_dead_fn(); return obs_missing_dead_data; }\n",
                encoding="utf-8",
            )
            (work / "real_support.c").write_text("int obs_real_seam(void) { return 42; }\n", encoding="utf-8")
            (work / "main_ok.c").write_text(
                "extern int obs_alive_entry(void);\nint mainCRTStartup(void) { return obs_alive_entry(); }\n",
                encoding="utf-8",
            )
            (work / "main_bad.c").write_text(
                "extern void obs_missing_dead_fn(void);\n"
                "int mainCRTStartup(void) { obs_missing_dead_fn(); return 0; }\n",
                encoding="utf-8",
            )

            for stem in ("rust_archive", "real_support", "main_ok", "main_bad"):
                subprocess.run(
                    [
                        "clang",
                        "--target=x86_64-pc-windows-msvc",
                        "-ffunction-sections",
                        "-fdata-sections",
                        "-c",
                        str(work / f"{stem}.c"),
                        "-o",
                        str(work / f"{stem}.obj"),
                    ],
                    check=True,
                    capture_output=True,
                )

            rust_lib = work / "libobs_rust.lib"
            support_lib = work / "support.lib"
            guard_lib = work / "guard.lib"
            subprocess.run(["llvm-lib", f"/OUT:{rust_lib}", str(work / "rust_archive.obj")], check=True)
            subprocess.run(["llvm-lib", f"/OUT:{support_lib}", str(work / "real_support.obj")], check=True)

            count = guard.generate_archive(rust_lib, guard_lib)
            self.assertEqual(count, 3)

            ok_exe = work / "ok.exe"
            subprocess.run(
                [
                    "lld-link",
                    "/NOLOGO",
                    "/NODEFAULTLIB",
                    "/SUBSYSTEM:CONSOLE",
                    "/ENTRY:mainCRTStartup",
                    "/DEBUG",
                    "/INCREMENTAL:NO",
                    "/OPT:REF",
                    str(work / "main_ok.obj"),
                    str(rust_lib),
                    str(support_lib),
                    str(guard_lib),
                    f"/OUT:{ok_exe}",
                ],
                check=True,
                capture_output=True,
            )
            self.assertEqual(guard.verify_executable(ok_exe), 0)
            self.assertTrue(ok_exe.is_file())

            bad_exe = work / "bad.exe"
            subprocess.run(
                [
                    "lld-link",
                    "/NOLOGO",
                    "/NODEFAULTLIB",
                    "/SUBSYSTEM:CONSOLE",
                    "/ENTRY:mainCRTStartup",
                    "/DEBUG",
                    "/INCREMENTAL:NO",
                    "/OPT:REF",
                    str(work / "main_bad.obj"),
                    str(rust_lib),
                    str(support_lib),
                    str(guard_lib),
                    f"/OUT:{bad_exe}",
                ],
                check=True,
                capture_output=True,
            )
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                rc = guard.verify_executable(bad_exe)
            self.assertEqual(rc, 1)
            self.assertIn("obs_missing_dead_fn", stderr.getvalue())
            self.assertFalse(bad_exe.exists(), "verify must delete executables with leaked live seam stubs")


if __name__ == "__main__":
    unittest.main()
