#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""Build OBS-Studio-Rust.app for macOS on Linux with Ninja and soldr's Darwin toolchain (#7122).

    uv run --no-project ci/macos_app_build.py --arch arm64 --rust-libobs ON

Steps: `soldr toolchain darwin --json` -> configure the `macos-cross-ci` preset with the toolchain file ->
build -> ci/macos_app_bundle.py verify -> dsymutil (Release only) -> pack
OBS-Studio-Rust-<arch>.app.tar.gz with its .sha256 and sign-manifest.json. Rust goes through soldr, never bare
cargo or rustc. The Xcode path (`cmake --preset macos` on a Mac) is a different, unchanged route.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

import host_platform

ROOT = Path(__file__).resolve().parent.parent
TRIPLES = {"arm64": "aarch64-apple-darwin", "x86_64": "x86_64-apple-darwin"}
SDK_VERSION = "26.5"
PRESET = "macos-cross-ci"
APP = "OBS-Studio-Rust.app"
# Pinned Linux Qt host tools (uic, moc, rcc): cmake/cross/CMakeLists.txt OBS_CROSS_HOST_QT_TAG
HOST_QT = ROOT / ".deps" / "host-qt6-6.11.1"


def toolchain_argv(arch: str) -> list[str]:
    return ["soldr", "toolchain", "darwin", "--target", TRIPLES[arch], "--sdk-version", SDK_VERSION, "--json"]


def configure_argv(arch: str, toolchain: dict, args: argparse.Namespace, launcher: str | None) -> list[str]:
    prefix_map = f"-ffile-prefix-map={ROOT}=."
    argv = [
        "cmake", "--preset", PRESET,
        f"-DCMAKE_TOOLCHAIN_FILE={toolchain['cmake_toolchain_file']}",
        f"-DCMAKE_OSX_ARCHITECTURES={arch}",
        f"-DCMAKE_BUILD_TYPE={args.config}",
        f"-DQT_HOST_PATH={args.qt_host_path}",
        f"-DENABLE_RUST_LIBOBS={args.rust_libobs}",
        f"-DCMAKE_C_FLAGS={prefix_map}",
        f"-DCMAKE_CXX_FLAGS={prefix_map}",
        f"-DCMAKE_OBJC_FLAGS={prefix_map}",
        f"-DCMAKE_OBJCXX_FLAGS={prefix_map}",
    ]
    if launcher:
        argv += ["-DENABLE_ZCCACHE=ON", f"-DOBS_ZCCACHE_LAUNCHER={launcher}"]
    return argv


def build_argv(args: argparse.Namespace) -> list[str]:
    return ["cmake", "--build", str(ROOT / "build_macos"), "--config", args.config, "--parallel"]


def verify_argv(arch: str, app: Path, manifest: Path) -> list[str]:
    return [
        "uv", "run", "--no-project", str(ROOT / "ci" / "macos_app_bundle.py"), "verify", str(app),
        "--arch", arch,
        "--inventory", str(ROOT / "ci" / "fixtures" / f"macos-app-inventory-{arch}.json"),
        "--sign-manifest", str(manifest),
    ]


def dsymutil_argv(toolchain: dict, app: Path, output: Path) -> list[str]:
    tool = toolchain.get("dsymutil", "dsymutil")
    return [str(tool), str(app / "Contents" / "MacOS" / "OBS Studio"), "-o", str(output)]


def pack_argv(app: Path, archive: Path) -> list[str]:
    # tar, not shutil: symlinks and modes must survive
    return ["tar", "-czf", str(archive), "-C", str(app.parent), app.name]


def run(argv: list[str], **kwargs) -> subprocess.CompletedProcess:
    print("+", " ".join(argv), flush=True)
    return subprocess.run(argv, check=True, cwd=ROOT, **kwargs)


def parse(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--arch", choices=sorted(TRIPLES), required=True)
    parser.add_argument("--config", default="RelWithDebInfo", choices=["Debug", "Release", "RelWithDebInfo", "MinSizeRel"])
    parser.add_argument("--rust-libobs", default="ON", choices=["ON", "OFF"])
    parser.add_argument("--output", type=Path, default=ROOT / "build_macos" / "dist")
    parser.add_argument("--qt-host-path", type=Path, default=HOST_QT)
    return parser.parse_args(argv)


def find_launcher() -> str | None:
    found = sorted((Path.home() / ".soldr").glob("v*/shims/images/*/zccache-soldr"), key=lambda p: p.stat().st_mtime)
    return str(found[-1]) if found else None


def main(argv: list[str]) -> int:
    args = parse(argv)
    if not host_platform.is_linux():
        print("macos_app_build.py cross builds on Linux; use the Xcode preset on a Mac", file=sys.stderr)
        return 2
    toolchain = json.loads(run(toolchain_argv(args.arch), stdout=subprocess.PIPE, text=True).stdout)
    os.environ["OBS_MACOS_ARCH"] = args.arch
    run(configure_argv(args.arch, toolchain, args, find_launcher()))
    run(build_argv(args))

    build = ROOT / "build_macos"
    app = next(build.rglob(APP), None) if not (build / args.config / APP).exists() else build / args.config / APP
    if app is None:
        print(f"{APP} was not produced under {build}", file=sys.stderr)
        return 1
    manifest = app.parent / "sign-manifest.json"
    run(verify_argv(args.arch, app, manifest))

    args.output.mkdir(parents=True, exist_ok=True)
    if args.config == "Release":
        run(dsymutil_argv(toolchain, app, args.output / f"{APP}.dSYM"))
    archive = args.output / f"OBS-Studio-Rust-{args.arch}.app.tar.gz"
    run(pack_argv(app, archive))
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    Path(f"{archive}.sha256").write_text(f"{digest}  {archive.name}\n")
    if manifest.exists():
        shutil.copy2(manifest, args.output / "sign-manifest.json")
    print(f"wrote {archive} ({digest})")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
