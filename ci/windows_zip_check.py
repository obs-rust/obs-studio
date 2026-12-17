#!/usr/bin/env -S uv run --script
"""Check the packaged Windows zip the way a user meets it (#626, #627).

    uv run ci/windows_zip_check.py check  <zip> [--run]
    uv run ci/windows_zip_check.py split-symbols <zip>

check: reads the DLL imports of every .exe/.dll in the zip (pure-Python PE
parser, so it needs no dumpbin and works on any host) and fails when one is a
Visual C++ runtime DLL (vcruntime140, msvcp140, ...) that the zip does not
carry. The CI runner has the redistributable installed, so merely launching
there cannot catch a missing runtime; the import check can. It also fails when
the zip carries PDBs (they belong in the separate symbols zip), has no
bin/64bit/obs64.exe or no plugins under core/, or carries the browser
source without Chromium's en-US locale pack. With --run it extracts the zip
to an empty directory and runs `obs64.exe --version` from bin/64bit; with
--expect-version V that must print "OBS-Studio-Rust V (based on OBS ...)" (#631).

split-symbols: moves every .pdb out of the zip into <zip stem>-symbols.zip.
"""

from __future__ import annotations

import argparse
import os
import re
import struct
import subprocess
import sys
import tempfile
import zipfile
from pathlib import PurePosixPath

# DLLs a Windows machine does not necessarily have: the Visual C++ runtime.
VC_RUNTIME = re.compile(
    r"^(vcruntime|msvcp|concrt|vcomp|vccorlib|mfc|vcamp)\d+(_\d+)?(d)?\.dll$"
)
EXPECTED_EXE = "bin/64bit/obs64.exe"
EXPECTED_MCP_BRIDGE = "bin/64bit/obs-studio-rust.exe"
EXPECTED_MCP_PLUGIN = "core/obs-mcp/obs-mcp.dll"
BROWSER_DLL = "core/obs-browser/libcef.dll"
BROWSER_FALLBACK_LOCALE = "core/obs-browser/locales/en-US.pak"


def _sections(data: bytes, pe: int):
    nsec = struct.unpack_from("<H", data, pe + 6)[0]
    optsize = struct.unpack_from("<H", data, pe + 20)[0]
    base = pe + 24 + optsize
    for i in range(nsec):
        vsize, va, rawsize, raw = struct.unpack_from("<IIII", data, base + 40 * i + 8)
        yield va, max(vsize, rawsize), raw


def _off(data: bytes, pe: int, rva: int) -> int:
    for va, size, raw in _sections(data, pe):
        if va <= rva < va + size:
            return rva - va + raw
    raise ValueError(f"RVA {rva:#x} is in no section")


def _cstr(data: bytes, off: int) -> str:
    return data[off : data.index(b"\0", off)].decode("ascii", "replace")


def imports(data: bytes) -> list[str]:
    """Lower-cased DLL names a PE file imports (normal and delay-load)."""
    if data[:2] != b"MZ":
        return []
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe : pe + 4] != b"PE\0\0":
        return []
    magic = struct.unpack_from("<H", data, pe + 24)[0]
    dirs = pe + 24 + (96 if magic == 0x10B else 112)
    ndirs = struct.unpack_from("<I", data, dirs - 4)[0]
    names: list[str] = []
    for index, entry, name_at in ((1, 20, 12), (13, 32, 4)):
        if index >= ndirs:
            continue
        rva, _ = struct.unpack_from("<II", data, dirs + 8 * index)
        if not rva:
            continue
        off = _off(data, pe, rva)
        while True:
            fields = data[off : off + entry]
            if len(fields) < entry or not any(fields):
                break
            name_rva = struct.unpack_from("<I", fields, name_at)[0]
            if name_rva:
                names.append(_cstr(data, _off(data, pe, name_rva)).lower())
            off += entry
    return names


def _missing_mcp_entries(lower: set[str]) -> list[str]:
    return [
        f"{expected} is not in the zip"
        for expected in (EXPECTED_MCP_PLUGIN, EXPECTED_MCP_BRIDGE)
        if expected.lower() not in lower
    ]


def _missing_vc_runtime_imports(
    zf: zipfile.ZipFile, names: list[str], lower: set[str]
) -> list[str]:
    out: list[str] = []
    for n in names:
        if not n.lower().endswith((".exe", ".dll")):
            continue
        # Windows searches the application directory and, for OBS modules,
        # the loaded DLL's directory; unrelated plugin directories do not
        # supply dependencies to the executable.
        directories = {
            PurePosixPath(EXPECTED_EXE).parent,
            PurePosixPath(n.lower()).parent,
        }
        for dep in sorted(set(imports(zf.read(n)))):
            if VC_RUNTIME.match(dep) and not any(
                str(directory / dep) in lower for directory in directories
            ):
                out.append(
                    f"{n} imports {dep}, which the zip does not contain in a loader search directory"
                )
    return out


def problems(zf: zipfile.ZipFile, *, require_mcp: bool = False) -> list[str]:
    names = [n for n in zf.namelist() if not n.endswith("/")]
    lower = {n.lower() for n in names}
    out: list[str] = []
    if EXPECTED_EXE not in names:
        out.append(f"{EXPECTED_EXE} is not in the zip")
    if require_mcp:
        out.extend(_missing_mcp_entries(lower))
    if not any(n.startswith("core/") and n.lower().endswith(".dll") for n in names):
        out.append("no plugin DLLs under core/")
    # The browser source falls back to Chromium's en-US strings for every
    # language whose pack is not shipped (OBS_CEF_LOCALES), so en-US must be.
    if BROWSER_DLL in lower and BROWSER_FALLBACK_LOCALE.lower() not in lower:
        out.append(f"{BROWSER_DLL} is in the zip but {BROWSER_FALLBACK_LOCALE} is not")
    pdbs = [n for n in names if n.lower().endswith(".pdb")]
    if pdbs:
        out.append(
            f"{len(pdbs)} PDBs in the zip (first: {pdbs[0]}); ship them in the symbols zip"
        )
    out.extend(_missing_vc_runtime_imports(zf, names, lower))
    return out


def version_problem(output: str, expected: str | None) -> str | None:
    """Why `obs64.exe --version` output is not the Rust beta `expected`, or None."""
    if not expected:
        return None
    want = f"OBS-Studio-Rust {expected} (based on OBS "
    if output.startswith(want):
        return None
    return f"expected {want!r}... from --version, got {output.strip()!r}"


def check(zip_path: str, run: bool, expect_version: str | None = None) -> int:
    with zipfile.ZipFile(zip_path) as zf:
        found = problems(zf, require_mcp=bool(expect_version))
        for p in found:
            print(f"::error::{p}")
        if found:
            return 1
        if run:
            with tempfile.TemporaryDirectory() as clean:
                zf.extractall(clean)
                bindir = os.path.join(clean, "bin", "64bit")
                env = dict(os.environ)
                env["PATH"] = os.path.join(
                    os.environ.get("SystemRoot", r"C:\Windows"), "System32"
                )
                r = subprocess.run(
                    [os.path.join(bindir, "obs64.exe"), "--version"],
                    cwd=bindir,
                    env=env,
                    capture_output=True,
                    text=True,
                    timeout=120,
                )
                print(r.stdout, r.stderr)
                if r.returncode != 0 or "OBS" not in r.stdout:
                    print(
                        f"::error::obs64.exe --version exited {r.returncode}: {r.stdout!r}"
                    )
                    return 1
                why = version_problem(r.stdout, expect_version)
                if why:
                    print(f"::error::{why}")
                    return 1
    print("zip ok")
    return 0


def split_symbols(zip_path: str) -> int:
    stem, _ = os.path.splitext(zip_path)
    sym, slim = f"{stem}-symbols.zip", f"{stem}.slim.tmp"
    with (
        zipfile.ZipFile(zip_path) as src,
        zipfile.ZipFile(slim, "w", zipfile.ZIP_DEFLATED) as keep,
        zipfile.ZipFile(sym, "w", zipfile.ZIP_DEFLATED) as pdb,
    ):
        for info in src.infolist():
            dst = pdb if info.filename.lower().endswith(".pdb") else keep
            dst.writestr(info, src.read(info), compress_type=zipfile.ZIP_DEFLATED)
    os.replace(slim, zip_path)
    print(f"symbols: {sym}")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("command", choices=["check", "split-symbols"])
    ap.add_argument("zip")
    ap.add_argument("--run", action="store_true")
    ap.add_argument(
        "--expect-version",
        help="full OBS-Studio-Rust release string --version must report (needs --run)",
    )
    a = ap.parse_args()
    if a.expect_version and not a.run:
        ap.error("--expect-version needs --run")
    return (
        check(a.zip, a.run, a.expect_version)
        if a.command == "check"
        else split_symbols(a.zip)
    )


if __name__ == "__main__":
    sys.exit(main())
