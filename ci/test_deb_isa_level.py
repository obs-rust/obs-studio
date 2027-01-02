#!/usr/bin/env -S uv run --script
"""The amd64 .deb starts on every x86-64 CPU (#8443, upstream obs-studio
issue 14417).

GitHub's ubuntu-26.04 image installs the amd64v3 builds of Ubuntu's packages.
Their gcc defaults to -march=x86-64-v3 and their Scrt1.o marks every linked
executable "x86 ISA needed: x86-64-v3", so the 1.1.2 .deb printed "CPU ISA
level is lower than required" and never started on a CPU without AVX2. The
Ubuntu build pins apt to the baseline variant and reinstalls the toolchain,
checks the compilers, and the release refuses a .deb with a marked ELF.

    uv run --no-project ci/test_deb_isa_level.py
"""

from __future__ import annotations

import os
import stat
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import app_identity_check
import build_ubuntu

ROOT = Path(__file__).resolve().parent.parent

# `readelf -n usr/bin/obs-studio-rust` of OBS-Studio-Rust-1.1.2-ubuntu-26.04-x86_64.deb.
NOTES_112_EXECUTABLE = """
Displaying notes found in: .note.gnu.build-id
  Owner                Data size \tDescription
  GNU                  0x00000014\tNT_GNU_BUILD_ID (unique build ID bitstring)
    Build ID: 41b6d62ea0274132926372a403e83efafac4b797

Displaying notes found in: .note.gnu.property
  Owner                Data size \tDescription
  GNU                  0x00000010\tNT_GNU_PROPERTY_TYPE_0
      Properties: x86 ISA needed: x86-64-baseline, x86-64-v2, x86-64-v3

Displaying notes found in: .note.ABI-tag
  Owner                Data size \tDescription
  GNU                  0x00000010\tNT_GNU_ABI_TAG (ABI version tag)
    OS: Linux, ABI: 3.2.0
"""
# The same note as a baseline link prints it (two properties on two lines).
NOTES_BASELINE_EXECUTABLE = """
Displaying notes found in: .note.gnu.property
  Owner                Data size \tDescription
  GNU                  0x00000020\tNT_GNU_PROPERTY_TYPE_0
      Properties: x86 ISA needed: x86-64-baseline
\tx86 ISA used: x86-64-baseline, x86-64-v2, x86-64-v3
"""
# The 1.1.2 libobs.so.30: no property note at all.
NOTES_LIBRARY = """
Displaying notes found in: .note.gnu.build-id
  Owner                Data size \tDescription
  GNU                  0x00000014\tNT_GNU_BUILD_ID (unique build ID bitstring)
"""

# `dpkg-query -W -f='${Package} ${Architecture-Variant}\n'` in ubuntu:26.04
# with APT::Architecture-Variants "amd64v3" after installing gcc g++ binutils
# libcurl4-openssl-dev (the runner's state), trimmed.
DPKG_ROWS_V3_RUNNER = """\
apt \n\
base-files \n\
binutils amd64v3
binutils-common amd64v3
binutils-x86-64-linux-gnu amd64v3
cpp amd64v3
cpp-15 amd64v3
cpp-15-x86-64-linux-gnu amd64v3
g++ amd64v3
g++-15 amd64v3
g++-15-x86-64-linux-gnu amd64v3
gcc amd64v3
gcc-15 amd64v3
gcc-15-base amd64v3
gcc-15-x86-64-linux-gnu amd64v3
libasan8 amd64v3
libatomic1 amd64v3
libbinutils amd64v3
libc-dev-bin amd64v3
libc6 amd64v3
libc6-dev amd64v3
libcc1-0 amd64v3
libcurl4-openssl-dev amd64v3
libcurl4t64 amd64v3
libgcc-15-dev amd64v3
libgcc-s1 amd64v3
libgomp1 amd64v3
libssl-dev amd64v3
libssl3t64 amd64v3
libstdc++-15-dev amd64v3
libstdc++6 amd64v3
libubsan1 amd64v3
linux-libc-dev amd64v3
zlib1g \n\
zlib1g-dev \n\
"""


class IsaNotesTest(unittest.TestCase):
    def test_reads_the_needed_levels_only(self):
        self.assertEqual(
            app_identity_check.x86_isa_needed(NOTES_112_EXECUTABLE),
            ["x86-64-baseline", "x86-64-v2", "x86-64-v3"],
        )
        self.assertEqual(app_identity_check.x86_isa_needed(NOTES_BASELINE_EXECUTABLE), ["x86-64-baseline"])
        self.assertEqual(app_identity_check.x86_isa_needed(NOTES_LIBRARY), [])
        # readelf --wide puts every property on one line.
        wide = "Properties: x86 ISA needed: x86-64-baseline, x86 feature used: x86, x86 ISA used: x86-64-baseline"
        self.assertEqual(app_identity_check.x86_isa_needed(wide), ["x86-64-baseline"])

    def test_a_v3_executable_fails_the_package(self):
        notes = {
            "usr/bin/obs-studio-rust": NOTES_112_EXECUTABLE,
            "usr/lib/x86_64-linux-gnu/obs-studio-rust/libobs.so.30": NOTES_LIBRARY,
        }
        with self.assertRaisesRegex(RuntimeError, r"usr/bin/obs-studio-rust: x86-64-v2, x86-64-v3"):
            app_identity_check.check_x86_isa_baseline(notes)

    def test_baseline_and_unmarked_files_pass(self):
        app_identity_check.check_x86_isa_baseline(
            {"usr/bin/obs-studio-rust": NOTES_BASELINE_EXECUTABLE, "usr/lib/libobs.so.30": NOTES_LIBRARY}
        )

    def test_elf_notes_reads_elf_files_only(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "usr/bin").mkdir(parents=True)
            (root / "usr/bin/tool").write_bytes(b"\x7fELF rest")
            (root / "usr/bin/script").write_text("#!/bin/sh\n")
            (root / "usr/bin/link").symlink_to("tool")
            calls = []

            def fake_run(cmd, **kwargs):
                calls.append(cmd)
                return mock.Mock(stdout=NOTES_112_EXECUTABLE)

            with mock.patch.object(app_identity_check.subprocess, "run", side_effect=fake_run):
                notes = app_identity_check.elf_notes(root)
        self.assertEqual(list(notes), ["usr/bin/tool"])
        self.assertEqual(len(calls), 1)
        self.assertEqual(calls[0][:2], ["readelf", "-n"])

    def test_the_deb_check_runs_the_isa_check(self):
        source = (ROOT / "ci/app_identity_check.py").read_text(encoding="utf-8")
        deb_branch = source.split('if args.kind == "deb":', 1)[1].split('elif args.kind == "rpm":', 1)[0]
        self.assertIn("check_x86_isa_baseline(elf_notes(", deb_branch)
        workflow = (ROOT / ".github/workflows/release-rust.yaml").read_text(encoding="utf-8")
        self.assertIn('ci/app_identity_check.py deb "$src"', workflow)


class BaselineToolchainTest(unittest.TestCase):
    def test_reinstalls_the_v3_toolchain_and_dev_packages(self):
        packages = build_ubuntu.packages_to_reinstall_as_baseline(DPKG_ROWS_V3_RUNNER)
        for name in (
            "gcc-15",
            "gcc-15-x86-64-linux-gnu",
            "g++-15-x86-64-linux-gnu",
            "cpp-15-x86-64-linux-gnu",
            "libc6-dev",
            "libc6",
            "libgcc-15-dev",
            "libstdc++-15-dev",
            "binutils-x86-64-linux-gnu",
            "libcurl4-openssl-dev",
            "linux-libc-dev",
        ):
            self.assertIn(name, packages)
        # Runtime libraries of the build machine never reach the binaries,
        # and baseline packages need no reinstall.
        for name in ("libcurl4t64", "libssl3t64", "gcc-15-base", "zlib1g-dev", "apt"):
            self.assertNotIn(name, packages)

    def test_baseline_machine_reinstalls_nothing(self):
        rows = "gcc-15 \nlibc6-dev \n"
        self.assertEqual(build_ubuntu.packages_to_reinstall_as_baseline(rows), [])

    def test_pin_writes_amd64v1_and_reinstalls(self):
        calls = []

        def fake_run(cmd, **kwargs):
            calls.append((cmd, kwargs.get("input")))
            if cmd[0] == "dpkg-query":
                return mock.Mock(stdout=DPKG_ROWS_V3_RUNNER)
            return mock.Mock(stdout="", returncode=0)

        with (
            mock.patch.object(build_ubuntu.platform, "machine", return_value="x86_64"),
            mock.patch.object(build_ubuntu.subprocess, "run", side_effect=fake_run),
        ):
            build_ubuntu.pin_baseline_apt_variant({})
        tee = [c for c in calls if c[0] == ["sudo", "tee", str(build_ubuntu.BASELINE_VARIANT_CONF)]]
        self.assertEqual(len(tee), 1)
        self.assertEqual(tee[0][1], 'APT::Architecture-Variants "amd64v1";\n')
        reinstall = [c[0] for c in calls if "--reinstall" in c[0]]
        self.assertEqual(len(reinstall), 1)
        self.assertIn("libc6-dev", reinstall[0])
        order = [c[0][1] if c[0][0] == "sudo" else c[0][0] for c in calls]
        self.assertEqual(order[:2], ["dpkg-query", "tee"])
        self.assertEqual([name for name in order if name == "apt-get"], ["apt-get", "apt-get"])

    def _pin_with_policy(self, policy: Path, *, fail: bool = False) -> list[str]:
        """Run the pin step; for each apt-get install, what policy-rc.d answers."""
        answers: list[str] = []

        def fake_run(cmd, **kwargs):
            if cmd[0] == "dpkg-query":
                return mock.Mock(stdout=DPKG_ROWS_V3_RUNNER)
            if cmd[1] == "tee" and cmd[2] == str(policy):
                policy.write_text(kwargs["input"])
            elif cmd[1] == "chmod":
                policy.chmod(int(cmd[2], 8))
            elif cmd[1] == "rm":
                policy.unlink()
            elif "install" in cmd:
                answers.append(str(real_run([str(policy), "php8.5-fpm", "restart"], check=False).returncode))
                if fail:
                    raise build_ubuntu.subprocess.CalledProcessError(100, cmd)
            return mock.Mock(stdout="", returncode=0)

        real_run = build_ubuntu.subprocess.run
        with (
            mock.patch.object(build_ubuntu, "SERVICE_POLICY", policy),
            mock.patch.object(build_ubuntu.platform, "machine", return_value="x86_64"),
            mock.patch.object(build_ubuntu.subprocess, "run", side_effect=fake_run),
        ):
            build_ubuntu.pin_baseline_apt_variant({})
        return answers

    @unittest.skipIf(os.name != "posix", "runs a shell script")
    def test_no_service_starts_while_apt_replaces_the_toolchain(self):
        """The runner's systemd stops answering during the upgrade, and the
        php8.5-fpm trigger then failed the build on its restart (#8481)."""
        with tempfile.TemporaryDirectory() as scratch:
            policy = Path(scratch) / "policy-rc.d"
            self.assertEqual(self._pin_with_policy(policy), ["101"])
            self.assertFalse(policy.exists(), "services stay disabled after the step")

            with self.assertRaises(build_ubuntu.subprocess.CalledProcessError):
                self._pin_with_policy(policy, fail=True)
            self.assertFalse(policy.exists(), "services stay disabled after a failed step")

    @unittest.skipIf(os.name != "posix", "runs a shell script")
    def test_an_existing_service_policy_is_kept(self):
        with tempfile.TemporaryDirectory() as scratch:
            policy = Path(scratch) / "policy-rc.d"
            policy.write_text("#!/bin/sh\nexit 104\n")
            policy.chmod(0o755)
            self.assertEqual(self._pin_with_policy(policy), ["104"])
            self.assertEqual(policy.read_text(), "#!/bin/sh\nexit 104\n")

    def test_pin_is_a_no_op_without_variants(self):
        calls = []

        def fake_run(cmd, **kwargs):
            calls.append(cmd)
            return mock.Mock(stdout="gcc-15 \nlibc6-dev \n")

        with (
            mock.patch.object(build_ubuntu.platform, "machine", return_value="x86_64"),
            mock.patch.object(build_ubuntu.subprocess, "run", side_effect=fake_run),
        ):
            build_ubuntu.pin_baseline_apt_variant({})
        self.assertEqual([c[0] for c in calls], ["dpkg-query"])

    def _fake_compiler(self, scratch: Path, macros: str) -> str:
        path = scratch / "fake-cc"
        path.write_text(f"#!/bin/sh\nprintf '%s\\n' '{macros}'\n")
        path.chmod(path.stat().st_mode | stat.S_IXUSR)
        return str(path)

    @unittest.skipIf(os.name != "posix", "uses a shell-script compiler")
    def test_a_v3_compiler_default_fails_the_build(self):
        with tempfile.TemporaryDirectory() as scratch:
            fake = self._fake_compiler(Path(scratch), "#define __AVX2__ 1")
            with (
                mock.patch.object(build_ubuntu.platform, "machine", return_value="x86_64"),
                self.assertRaisesRegex(RuntimeError, r"__AVX2__"),
            ):
                build_ubuntu.check_baseline_toolchain({"CC": fake, "CXX": fake, "PATH": os.environ["PATH"]})

    @unittest.skipIf(os.name != "posix", "uses a shell-script compiler")
    def test_a_baseline_compiler_passes(self):
        # Not the host compiler: GitHub's ubuntu-26.04 cc defines __AVX2__
        # until the build pins the baseline variant (#8443).
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "fake-cc"
            path.write_text(
                '#!/bin/sh\ncase " $* " in *" -dM "*) echo "#define __SSE2__ 1";; '
                '*) while [ $# -gt 0 ]; do [ "$1" = -o ] && : > "$2"; shift; done;; esac\n'
            )
            path.chmod(path.stat().st_mode | stat.S_IXUSR)
            with mock.patch.object(build_ubuntu.platform, "machine", return_value="x86_64"):
                build_ubuntu.check_baseline_toolchain({"CC": str(path), "CXX": str(path), "PATH": os.environ["PATH"]})

    def test_build_pins_before_any_install_and_checks_after(self):
        order = []
        names = ("pin_baseline_apt_variant", "check_ubuntu_requirements", "setup_zccache", "check_baseline_toolchain")
        patches = [
            mock.patch.object(build_ubuntu, name, side_effect=lambda *a, n=name, **k: order.append(n))
            for name in names
        ]
        patches.append(
            mock.patch.object(
                build_ubuntu,
                "setup_ubuntu_deps",
                side_effect=lambda *a, **k: order.append("setup_ubuntu_deps") or Path("/cef"),
            )
        )
        patches.append(mock.patch.object(build_ubuntu, "run_checked"))
        patches.append(mock.patch.object(build_ubuntu, "run_cmake_build_with_zccache_retry", return_value=1))
        for patch in patches:
            patch.start()
        try:
            args = mock.Mock(project_root=str(ROOT), skip_fetch=True, target="ubuntu-x86_64", config="Release", debug=False)
            build_ubuntu.cmd_build(args)
        finally:
            for patch in patches:
                patch.stop()
        self.assertEqual(
            order,
            [
                "pin_baseline_apt_variant",
                "check_ubuntu_requirements",
                "setup_zccache",
                "setup_ubuntu_deps",
                "check_baseline_toolchain",
            ],
        )


if __name__ == "__main__":
    unittest.main()
