#!/usr/bin/env -S uv run --script
"""Compare a Windows app package with the one MSVC built (#7840). Runs on any host.

    uv run ci/windows_app_verify.py check <install dir> [--build <build dir>] [--release]
    uv run ci/windows_app_verify.py update <native package dir>

check: every .exe, .dll and .pyd of the native package is there and nothing else, and our own files still export
every name. New exports are listed and pass, so a port that adds API needs no change here. Batch files need CRLF line
ends: cmd.exe can miss a goto label without them. With --build it also reads
each Rust archive the app's link commands name: only libobs may define DllMain, and no plugin may use an adapter that
libobs keeps to itself. The 32-bit helpers are not built on Linux yet (#7841): without them the check prints that, and
fails with --release.

update: writes the inventory from a native package. Third-party files are listed by name only.
"""

from __future__ import annotations

import argparse
import json
import re
import struct
import subprocess
import sys
from collections.abc import Callable
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_plugin_staticlib_adapters import adapter_references, entry_points
from windows_zip_check import _cstr, _off

INVENTORY = Path(__file__).resolve().parent / "fixtures" / "windows-app-inventory-x64.json"
BINARIES = (".exe", ".dll", ".pyd")
OWN = re.compile(r"bin/64bit/(?:lib)?obs[^/]*|bin/64bit/w32-pthreads\.dll|core/.*|data/obs-scripting/.*")
CEF = re.compile(r"core/obs-browser/(?:chrome_elf|libcef|libEGL|libGLESv2)\.dll")
LIBOBS_ARCHIVE = "libobs_rust.lib"

# File name in the package -> its exported names, or None for a third-party file.
Inventory = dict[str, list[str] | None]


def is_32_bit_helper(name: str) -> bool:
    return re.search(r"32\.(?:dll|exe)$", name) is not None and name.startswith("core/")


def exports(data: bytes) -> list[str]:
    """The names a PE file exports."""
    pe = struct.unpack_from("<I", data, 0x3C)[0] if data[:2] == b"MZ" else 0
    if not pe or data[pe : pe + 4] != b"PE\0\0":
        raise ValueError("not a PE file")
    directories = pe + 24 + (96 if struct.unpack_from("<H", data, pe + 24)[0] == 0x10B else 112)
    rva = struct.unpack_from("<I", data, directories)[0]
    if not rva:
        return []
    table = _off(data, pe, rva)
    count, _, names = struct.unpack_from("<III", data, table + 24)
    if not count:
        return []
    pointers = struct.unpack_from(f"<{count}I", data, _off(data, pe, names))
    return sorted(_cstr(data, _off(data, pe, pointer)) for pointer in pointers)


def binaries(root: Path) -> dict[str, Path]:
    found = (path for path in root.rglob("*") if path.suffix.lower() in BINARIES and path.is_file())
    return {path.relative_to(root).as_posix(): path for path in sorted(found)}


def read_inventory(path: Path = INVENTORY) -> Inventory:
    data: Inventory = json.loads(path.read_text(encoding="utf-8"))
    return data


def package_problems(root: Path, inventory: Inventory, release: bool = False) -> list[str]:
    files = binaries(root)
    out = []
    for name, expected in inventory.items():
        path = files.get(name)
        if path is None:
            if not is_32_bit_helper(name):
                out.append(f"{name} is missing")
            elif release:
                out.append(f"{name} is missing: the 32-bit helpers are not built on Linux (#7841)")
            else:
                print(f"NOT IN THIS BUILD: {name} (32-bit, #7841). Do not release it.")
        elif path.read_bytes()[:2] != b"MZ":
            out.append(f"{name} is not a PE file")
        elif expected is not None:
            actual = set(exports(path.read_bytes()))
            out += [f"{name} does not export {symbol}" for symbol in sorted(set(expected) - actual)]
            for symbol in sorted(actual - set(expected)):
                print(f"new export in {name}: {symbol}")
    for path in sorted(root.rglob("*.bat")):
        data = path.read_bytes()
        if data.count(b"\n") != data.count(b"\r\n"):
            out.append(f"{path.relative_to(root).as_posix()} has LF line ends")
    return out + [f"{name} is not in the native package" for name in files if name not in inventory]


def linked_archives(ninja: str) -> dict[str, list[str]]:
    """The static archives of this build that each link command names, without the import libraries it made."""
    links: dict[str, list[str]] = {}
    import_libraries: set[str] = set()
    for block in re.split(r"\n(?=build )", ninja):
        head = re.match(r"build ([^:\n]+): \w+_(?:SHARED|MODULE)_LIBRARY_LINKER_|build ([^:\n]+): \w+_EXECUTABLE_LINKER_", block)
        if head is None:
            continue
        outputs = (head[1] or head[2]).replace("|", " ").split()
        import_libraries.update(name for name in outputs if name.endswith(".lib"))
        import_libraries.update(re.findall(r"^  TARGET_IMPLIB = (\S+)", block, re.M))
        used = re.findall(r"^  LINK_LIBRARIES = (.*)$", block, re.M)
        names = [word.removeprefix("/WHOLEARCHIVE:") for line in used for word in line.split()]
        links[outputs[0]] = sorted({n for n in names if n.endswith(".lib") and "/" in n and not n.startswith("/")})
    return {target: [n for n in names if n not in import_libraries] for target, names in links.items()}


def archive_problems(name: str, dump: str) -> list[str]:
    if Path(name).name == LIBOBS_ARCHIVE:
        return []
    return [f"{name}: {problem}" for problem in entry_points(dump) + adapter_references(dump)]


def build_problems(build: Path, ninja: str, read: Callable[[Path], str]) -> list[str]:
    links = linked_archives(ninja)
    dumps = {name: read(build / name) for name in sorted({name for names in links.values() for name in names})}
    rust = [name for name, dump in dumps.items() if ".rcgu.o" in dump]
    if not rust:
        raise ValueError(f"{build}: no Rust archive in any link command; the check read nothing")
    print(f"{len(rust)} Rust archives in {len(links)} links")
    return [problem for name in rust for problem in archive_problems(name, dumps[name])]


def readobj() -> str:
    command = ["soldr", "cc", "--target", "x86_64-pc-windows-msvc", "--print-ar"]
    archiver = subprocess.run(command, capture_output=True, text=True, check=True).stdout.strip()
    return str(Path(archiver).with_name("llvm-readobj"))


def update(native: Path) -> None:
    inventory: Inventory = {}
    for name, path in binaries(native).items():
        own = OWN.fullmatch(name) and not CEF.fullmatch(name)
        inventory[name] = exports(path.read_bytes()) if own else None
    INVENTORY.write_text(json.dumps(inventory, indent=1) + "\n", encoding="utf-8")
    print(f"wrote {INVENTORY}: {len(inventory)} files")


def main() -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    check = commands.add_parser("check")
    check.add_argument("package", type=Path)
    check.add_argument("--build", type=Path, help="the build directory, to read the linked Rust archives")
    check.add_argument("--release", action="store_true", help="fail without the 32-bit helpers")
    commands.add_parser("update").add_argument("package", type=Path)
    args = parser.parse_args()
    if args.command == "update":
        update(args.package)
        return 0
    problems = package_problems(args.package, read_inventory(), release=args.release)
    if args.build:
        tool = readobj()

        def symbols(archive: Path) -> str:
            return subprocess.run([tool, "--symbols", str(archive)], capture_output=True, text=True, check=True).stdout

        problems += build_problems(args.build, (args.build / "build.ninja").read_text(encoding="utf-8"), symbols)
    for problem in problems:
        print(f"::error::{problem}")
    print("windows app: " + (f"{len(problems)} problems" if problems else "ok"))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
