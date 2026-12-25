#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.14"
# ///
"""Link Windows MSVC Rust categories and selected Tier 2 fixtures from Linux.

    uv run --no-project ci/windows_link_check.py

CI runs categories independently with OBS_CMOCKA_LINK=false; the two required
cmocka-link matrix jobs own Tier 2 coverage. Local default coverage is unchanged.
Every non-docs fallback PR and merge group links the eight category binaries,
including the C oracle (#3919), and builds each plugin's Rust staticlib on its
own to check it names no libobs-internal adapter (#7029). For libobs and registration/support changes,
LANES["cmocka_link"] also selects Windows and Darwin hybrid libobs and every configured cmocka
`*_rust` executable (#5189). The latter uses the real registrations, deferred
support fragments, soldr's LLVM, Windows SDK and Apple SDK. Nothing is executed.

OBS_CMOCKA_LINK=false keeps category-only coverage for unrelated changes.
Existing client proofs cover category links only; selected cmocka links always
run on PRs, including trusted member PRs, and on merge groups.
"""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

import cmocka_link_check
import test_plugin_staticlib_adapters

import local_gate

TARGET = "x86_64-pc-windows-msvc"


def link_args(target: str = TARGET) -> list[str]:
    """The cargo arguments: build and link every test binary, run none.

    The C oracle is included on purpose: its archive members are exactly what
    COFF selection pulls into an unrelated harness (#3918).
    """
    return ["test", "--workspace", "--no-run", "--locked", "--target", target]


# Plugin staticlibs that CMake builds on their own (corrosion_import_crate) and
# links next to libobs's import library, with their archive name.
PLUGIN_STATICLIBS = {"obs-asio-native": "obs_asio.lib"}


def check_plugin_staticlibs(target: str = TARGET) -> None:
    """Build each plugin staticlib alone, as CMake does, and read its archive.

    Built alone, Cargo resolves the staticlib's own features, not the
    workspace's, so this sees what win-asio links. Release-only plugin links
    are where a libobs-internal reference fails (#7029); PR CI never links them.
    """
    readobj = Path(subprocess.run(["soldr", "cc", "--target", target, "--print-ar"], cwd=local_gate.ROOT,
                                  capture_output=True, text=True, check=True).stdout.strip()).with_name("llvm-readobj")
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR") or local_gate.ROOT / "target")
    failures = []
    for package, archive in PLUGIN_STATICLIBS.items():
        local_gate.soldr_cargo(["build", "-p", package, "--locked", "--target", target])
        failures += test_plugin_staticlib_adapters.check_archive(target_dir / target / "debug" / archive, str(readobj))
    if failures:
        raise SystemExit("plugin staticlibs reference libobs-internal adapters or define DllMain:\n" + "\n".join(failures))
    print("plugin staticlibs: no libobs-internal adapter references, no DllMain", flush=True)


def main() -> int:
    local_gate.add_target(TARGET)
    local_gate.soldr_cargo(link_args())
    check_plugin_staticlibs()
    if os.environ.get("OBS_CMOCKA_LINK", "true") == "true":
        cmocka_link_check.link("win-x64", cmocka_link_check.ROOT / "build_cmocka_link_win-x64", 4)
        cmocka_link_check.link("mac-arm64", cmocka_link_check.ROOT / "build_cmocka_link_mac-arm64", 4)
    return 0


if __name__ == "__main__":
    sys.exit(main())
