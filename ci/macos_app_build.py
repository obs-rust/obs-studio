#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["swig==4.1.0"]
# ///
"""Build OBS-Studio-Rust.app for macOS on Linux with Ninja and soldr's Darwin toolchain (#7122).

    uv run --no-project ci/macos_app_build.py --arch arm64 --rust-libobs ON

Steps: `soldr toolchain darwin --json` -> configure the `macos-cross-ci` preset with the toolchain file ->
build -> ci/macos_app_bundle.py verify -> dsymutil (Release only) -> pack
OBS-Studio-Rust-<arch>.app.tar.gz with its .sha256 and sign-manifest.json. The camera extension is packed on its
own as OBS-Studio-Rust-<arch>.systemextension.tar.gz, never into the app: only ci/macos_sign.py knows whether there
is a provisioning profile, and an app without one must ship without the extension (#7997). Rust goes through soldr, never bare
cargo or rustc. The Xcode path (`cmake --preset macos` on a Mac) is a different, unchanged route.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shlex
import shutil
import subprocess
import sys
import tarfile
import urllib.request
from pathlib import Path

import host_platform

ROOT = Path(__file__).resolve().parent.parent
TRIPLES = {"arm64": "aarch64-apple-darwin", "x86_64": "x86_64-apple-darwin"}
SDK_VERSION = "26.5"
PRESET = "macos-cross-ci"
APP = "OBS-Studio-Rust.app"
# Pinned Linux Qt host tools (uic, moc, rcc): cmake/cross/host-qt.cmake OBS_CROSS_HOST_QT_TAG
HOST_QT = ROOT / ".deps" / "host-qt6-6.11.1"
# obs-deps ships a Mach-O swig 4.1.0 that a Linux host cannot run; the script's own swig==4.1.0 wheel
# (dependencies above) is the matching host build (#7181).
# _obspython.so needs the target's Python headers and libpython (3.8...<3.12, shared/obs-scripting); a Linux host has
# neither for Darwin, so use python-build-standalone's pinned macOS build (#7181).
TARGET_PYTHON_VERSION = "3.11"
TARGET_PYTHON_URL = "https://github.com/astral-sh/python-build-standalone/releases/download/20240726/{name}"
TARGET_PYTHON = {
    "arm64": ("cpython-3.11.9+20240726-aarch64-apple-darwin-install_only.tar.gz",
              "cbdac9462bab9671c8e84650e425d3f43b775752a930a2ef954a0d457d5c00c3"),
    "x86_64": ("cpython-3.11.9+20240726-x86_64-apple-darwin-install_only.tar.gz",
               "dc3174666a30f4c38d04e79a80c3159b4b3aa69597c4676701c8386696811611"),
}


def toolchain_argv(arch: str) -> list[str]:
    return ["soldr", "toolchain", "darwin", "--target", TRIPLES[arch], "--sdk-version", SDK_VERSION, "--json"]


def prepare_lipo(directory: Path, path: str) -> None:
    """Clang invokes lipo by name when building the universal camera and audio plug-ins."""
    if shutil.which("lipo", path=path):
        return
    for name in ["llvm-lipo", *(f"llvm-lipo-{v}" for v in range(23, 17, -1))]:
        tool = shutil.which(name, path=path)
        if tool:
            directory.mkdir(parents=True, exist_ok=True)
            link = directory / "lipo"
            link.unlink(missing_ok=True)
            link.symlink_to(Path(tool).absolute())
            return
    raise FileNotFoundError("install LLVM with llvm-lipo to build the universal macOS plug-ins")


def mach_o_tools(toolchain: dict, directory: Path) -> dict[str, Path]:
    """install_name_tool and otool for CMake's Apple bin-utils checks (#7181).

    soldr 0.9.68's Darwin closure ships neither (forge-ci/soldr#5158), but it ships llvm-objcopy and
    llvm-objdump, which act as llvm-install-name-tool and llvm-otool when called by those names (as its
    llvm-strip already does). Link them under those names in `directory`; a toolchain that names its own
    install_name_tool/otool wins.
    """
    if toolchain.get("install_name_tool") and toolchain.get("otool"):
        return {"CMAKE_INSTALL_NAME_TOOL": Path(toolchain["install_name_tool"]), "CMAKE_OTOOL": Path(toolchain["otool"])}
    wanted = {
        "CMAKE_INSTALL_NAME_TOOL": ("llvm-install-name-tool", Path(toolchain["ar"]).parent / "llvm-objcopy"),
        "CMAKE_OTOOL": ("llvm-otool", Path(toolchain["swiftc"]).parent / "llvm-objdump"),
    }
    directory.mkdir(parents=True, exist_ok=True)
    tools: dict[str, Path] = {}
    for variable, (name, target) in wanted.items():
        if not target.is_file():
            raise FileNotFoundError(f"{target} is missing from the soldr Darwin toolchain; {name} needs it")
        link = directory / name
        if link.is_symlink() or link.exists():
            link.unlink()
        link.symlink_to(target)
        tools[variable] = link
    return tools


def host_swig(interpreter: Path | None = None) -> Path:
    """The host swig from this script's uv environment, else from PATH."""
    candidate = Path(interpreter or sys.executable).parent / "swig"
    if candidate.is_file():
        return candidate
    found = shutil.which("swig")
    if not found:
        raise FileNotFoundError("no host swig: run this script with uv so its swig==4.1.0 dependency is installed")
    return Path(found)


def host_python() -> Path:
    """FindPython needs a Linux interpreter matching the target headers even on Python 3.14 runners."""
    command = shlex.split(f"uv run --no-project --python {TARGET_PYTHON_VERSION} python -c")
    command.append("import sys; print(sys.executable)")
    return Path(subprocess.check_output(command, text=True).strip())


def target_python_vars(root: Path) -> dict[str, Path]:
    return {
        "Python_INCLUDE_DIR": root / "include" / f"python{TARGET_PYTHON_VERSION}",
        "Python_LIBRARY": root / "lib" / f"libpython{TARGET_PYTHON_VERSION}.dylib",
    }


def target_python(arch: str, deps: Path) -> dict[str, Path]:
    """The pinned macOS Python FindPython needs for _obspython.so, fetched and checked once into `deps`."""
    name, digest = TARGET_PYTHON[arch]
    root = (deps / name.removesuffix(".tar.gz")).joinpath("python/")  # the archive's top directory
    variables = target_python_vars(root)
    if all(path.exists() for path in variables.values()):
        return variables
    deps.mkdir(parents=True, exist_ok=True)
    archive = deps / name
    if not archive.exists() or hashlib.sha256(archive.read_bytes()).hexdigest() != digest:
        url = TARGET_PYTHON_URL.format(name=name.replace("+", "%2B"))
        print("+ download", url, flush=True)
        urllib.request.urlretrieve(url, archive)
    actual = hashlib.sha256(archive.read_bytes()).hexdigest()
    if actual != digest:
        archive.unlink()
        raise RuntimeError(f"{name}: sha256 {actual}, expected {digest}")
    with tarfile.open(archive) as tar:
        tar.extractall(root.parent, filter="data")
    return variables


def configure_argv(arch: str, toolchain: dict, args: argparse.Namespace, launcher: str | None,
                   tools: dict[str, Path] | None = None) -> list[str]:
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
    argv += [f"-D{variable}={path}" for variable, path in (tools or {}).items()]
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


def verify_extension_argv(arch: str, extension: Path) -> list[str]:
    return ["uv", "run", "--no-project", str(ROOT / "ci" / "macos_app_bundle.py"), "verify-extension", str(extension),
            "--arch", arch]


def find_extension(build: Path) -> Path | None:
    """The camera extension beside the app; one inside an app would ship without a profile."""
    found = [path for path in sorted((build / "plugins" / "mac-virtualcam").rglob("*.systemextension")) if path.is_dir()]
    return found[0] if len(found) == 1 else None


def dsymutil_argv(toolchain: dict, app: Path, output: Path) -> list[str]:
    tool = toolchain.get("dsymutil", "dsymutil")
    return [str(tool), str(app / "Contents" / "MacOS" / app.stem), "-o", str(output)]


def pack_argv(app: Path, archive: Path) -> list[str]:
    # tar, not shutil: symlinks and modes must survive
    return ["tar", "-czf", str(archive), "-C", str(app.parent), app.name]


def cmake_env(environ: dict[str, str], toolchain: dict) -> dict[str, str]:
    """CMake runs cargo through soldr (Corrosion parses `cargo --version`), so keep its output raw even
    when an agent harness set SOLDR_PORCELAIN=1; cc-rs build scripts find the Darwin SDK through SDKROOT,
    as xcrun is not there on Linux (#7181)."""
    return {**environ, "SOLDR_PORCELAIN": "0", "SOLDR_VERDICTS": "off", "SDKROOT": str(toolchain["sdk"])}


def pack(bundle: Path, archive: Path) -> str:
    """Pack a bundle and write the .sha256 the signing job checks; returns the digest."""
    run(pack_argv(bundle, archive))
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    Path(f"{archive}.sha256").write_text(f"{digest}  {archive.name}\n")
    return digest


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


def prepare_tools(arch: str, toolchain: dict) -> dict[str, Path]:
    """Prepare the same target SDK and host tools for building and analysis."""
    # The Darwin SDK provides C and Swift tools. Rust std is a separate target component.
    run(["soldr", "rustup", "target", "add", TRIPLES[arch]])
    os.environ.update(cmake_env({**os.environ, "OBS_MACOS_ARCH": arch}, toolchain))
    directory = ROOT / "build_macos" / "cross-tools"
    prepare_lipo(directory, os.environ["PATH"])
    os.environ["PATH"] = f"{directory}{os.pathsep}{os.environ['PATH']}"
    return {
        **mach_o_tools(toolchain, directory),
        "SWIG_EXECUTABLE": host_swig(),
        "Python_EXECUTABLE": host_python(),
        **target_python(arch, ROOT / ".deps"),
    }


def main(argv: list[str]) -> int:
    args = parse(argv)
    if not host_platform.is_linux():
        print("macos_app_build.py cross builds on Linux; use the Xcode preset on a Mac", file=sys.stderr)
        return 2
    toolchain = json.loads(run(toolchain_argv(args.arch), stdout=subprocess.PIPE, text=True).stdout)
    tools = prepare_tools(args.arch, toolchain)
    run(configure_argv(args.arch, toolchain, args, find_launcher(), tools))
    run(build_argv(args))

    build = ROOT / "build_macos"
    app = next(build.rglob(APP), None) if not (build / args.config / APP).exists() else build / args.config / APP
    if app is None:
        print(f"{APP} was not produced under {build}", file=sys.stderr)
        return 1
    manifest = app.parent / "sign-manifest.json"
    run(verify_argv(args.arch, app, manifest))
    extension = find_extension(build)
    if extension is None:
        print("the build produced no single mac-camera-extension bundle", file=sys.stderr)
        return 1
    run(verify_extension_argv(args.arch, extension))

    args.output.mkdir(parents=True, exist_ok=True)
    if args.config == "Release":
        run(dsymutil_argv(toolchain, app, args.output / f"{APP}.dSYM"))
    archive = args.output / f"OBS-Studio-Rust-{args.arch}.app.tar.gz"
    digest = pack(app, archive)
    pack(extension, args.output / f"OBS-Studio-Rust-{args.arch}.systemextension.tar.gz")
    if manifest.exists():
        shutil.copy2(manifest, args.output / "sign-manifest.json")
    print(f"wrote {archive} ({digest})")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
