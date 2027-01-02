#!/usr/bin/env -S uv run --no-project --script
"""Build, sign and round-trip the Windows BETA MSI installer (#3476).

    uv run --no-project ci/windows_msi.py build --build-dir build_x64 --config RelWithDebInfo
    uv run --no-project ci/windows_msi.py sign --msi pkg/OBS-Studio-Rust-...-windows-x64.msi
    uv run --no-project ci/windows_msi.py roundtrip --msi ... [--require-signature]

`build` installs the pinned WiX .NET tool and its UI extension, then runs
`cpack -G WIX` in an already built and packaged build directory, so the MSI
holds the same install tree as the portable ZIP (minus the PDBs, see
cmake/windows/cpack-wix-generator.cmake). It prints the MSI path.

`sign` signs the MSI with signtool when `WINDOWS_SIGNING_PFX_BASE64` (and
`WINDOWS_SIGNING_PFX_PASSWORD`) are set; without them it leaves the MSI
unsigned and says so. It writes `signed=true|false` to `GITHUB_OUTPUT`.

`roundtrip` is what a user does: a silent per-machine install into a chosen
directory (`INSTALL_ROOT`, the directory the installer UI lets you pick),
then checks obs64.exe, the Start menu shortcut and the BETA entry in
Add/Remove Programs; then a silent uninstall and checks all three are gone.
It checks the Virtual Camera registration the same way (#8460), and then that
a second install and uninstall leave another installation's camera alone.
It checks `Get-AuthenticodeSignature` first: `Valid` is required with
`--require-signature`, otherwise an unsigned MSI is reported as a warning.
"""

from __future__ import annotations

import argparse
import base64
import os
from pathlib import Path
import subprocess
import sys
import tempfile

WIX_VERSION = "4.0.6"
PRODUCT_NAME = "OBS-Studio-Rust BETA"
EXECUTABLE = Path("bin/64bit/obs64.exe")
CAMERA_DATA = Path("core/win-dshow/data")
# VIRTUALCAM_GUID in CMakePresets.json, the same as upstream OBS Studio's.
CAMERA_CLSID = "{A3FCE0F5-3493-419F-958A-ABA1250EC20B}"
VIDEO_INPUT_CATEGORY = "{860BB310-5D01-11D0-BD3B-00A0C911CE86}"
CLSID_KEY = r"SOFTWARE\Classes\CLSID"
TIMESTAMP_URL = "http://timestamp.digicert.com"


def run(command: list[str], cwd: Path | None = None) -> int:
    print("+ " + " ".join(command), flush=True)
    return subprocess.run(command, cwd=cwd, check=False).returncode


def github_output(key: str, value: str) -> None:
    path = os.environ.get("GITHUB_OUTPUT")
    if path:
        with open(path, "a", encoding="utf-8") as output:
            output.write(f"{key}={value}\n")


def find_msi(build_dir: Path) -> Path:
    found = sorted(build_dir.glob("*.msi"))
    if len(found) != 1:
        raise SystemExit(
            f"expected one MSI in {build_dir}, found {[p.name for p in found]}"
        )
    return found[0]


def build(arguments: argparse.Namespace) -> int:
    build_dir = Path(arguments.build_dir)
    for command in (
        ["dotnet", "tool", "update", "--global", "wix", "--version", WIX_VERSION],
        ["wix", "extension", "add", "--global", f"WixToolset.UI.wixext/{WIX_VERSION}"],
    ):
        if run(command) != 0:
            return 1
    for stale in build_dir.glob("*.msi"):
        stale.unlink()
    if run(["cpack", "-G", "WIX", "-C", arguments.config], cwd=build_dir) != 0:
        return 1
    print(find_msi(build_dir))
    return 0


def signtool() -> str:
    configured = os.environ.get("SIGNTOOL")
    if configured:
        return configured
    kits = Path("C:/Program Files (x86)/Windows Kits/10/bin")
    tools = sorted(kits.glob("10.*/x64/signtool.exe"))
    if not tools:
        raise SystemExit("signtool.exe not found in the Windows SDK")
    return str(tools[-1])


def sign(arguments: argparse.Namespace) -> int:
    pfx = os.environ.get("WINDOWS_SIGNING_PFX_BASE64", "").strip()
    if not pfx:
        print(
            "::warning::WINDOWS_SIGNING_PFX_BASE64 is not set; the MSI stays unsigned"
        )
        github_output("signed", "false")
        return 0
    with tempfile.TemporaryDirectory() as directory:
        certificate = Path(directory) / "signing.pfx"
        certificate.write_bytes(base64.b64decode(pfx))
        status = run(
            [
                signtool(),
                "sign",
                "/fd",
                "sha256",
                "/tr",
                TIMESTAMP_URL,
                "/td",
                "sha256",
                "/d",
                PRODUCT_NAME,
                "/f",
                str(certificate),
                "/p",
                os.environ.get("WINDOWS_SIGNING_PFX_PASSWORD", ""),
                arguments.msi,
            ]
        )
    if status != 0:
        return 1
    github_output("signed", "true")
    return 0


def windows_powershell(
    environ: dict[str, str] | None = None,
) -> tuple[str, dict[str, str]]:
    """Windows PowerShell 5.1 and a child environment its modules autoload in.

    The workflow step shell is pwsh (PowerShell 7), which exports its own
    PSModulePath (Documents\\PowerShell, Program Files\\PowerShell[\\7]). A
    5.1 child inheriting it cannot autoload Microsoft.PowerShell.Security, so
    Get-AuthenticodeSignature fails with CouldNotAutoloadMatchingModule. 5.1
    ships with every Windows image, so it is kept (no dependency on pwsh);
    only the PowerShell 7 module directories are dropped and the 5.1 ones
    put first.
    """

    environ = dict(os.environ if environ is None else environ)
    system_root = (
        environ.get("SystemRoot") or environ.get("SYSTEMROOT") or r"C:\Windows"
    )
    program_files = environ.get("ProgramFiles") or r"C:\Program Files"
    home = environ.get("USERPROFILE") or ""
    shell_home = system_root + r"\System32\WindowsPowerShell\v1.0"
    defaults = [
        *([home + r"\Documents\WindowsPowerShell\Modules"] if home else []),
        program_files + r"\WindowsPowerShell\Modules",
        shell_home + r"\Modules",
    ]
    inherited = [
        entry
        for entry in environ.get("PSModulePath", "").split(";")
        if entry and "\\powershell\\" not in entry.lower().replace("/", "\\") + "\\"
    ]
    paths: list[str] = []
    for entry in defaults + inherited:
        if entry.lower() not in (p.lower() for p in paths):
            paths.append(entry)
    environ["PSModulePath"] = ";".join(paths)
    return shell_home + r"\powershell.exe", environ


def signature_status(msi: Path) -> str:
    literal = str(msi).replace("'", "''")
    shell, environ = windows_powershell()
    result = subprocess.run(
        [
            shell,
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$ErrorActionPreference = 'Stop'; "
            "Import-Module Microsoft.PowerShell.Security; "
            f"(Get-AuthenticodeSignature -LiteralPath '{literal}' -ErrorAction Stop)"
            ".Status.ToString()",
        ],
        env=environ,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode:
        raise RuntimeError(
            f"Get-AuthenticodeSignature failed for {msi} "
            f"(PowerShell exit code {result.returncode}); "
            f"stderr: {result.stderr.strip() or '<empty>'}; "
            f"stdout: {result.stdout.strip() or '<empty>'}"
        )
    return result.stdout.strip()


def check_signature(status: str, required: bool) -> str | None:
    """None when acceptable, else the error. Unsigned is a warning unless required."""

    if status == "Valid":
        return None
    if status == "NotSigned" and not required:
        print("::warning::the MSI is not Authenticode signed")
        return None
    return f"Get-AuthenticodeSignature returned {status}, want Valid"


def start_menu_shortcut() -> Path:
    programs = (
        Path(os.environ.get("ProgramData", "C:/ProgramData"))
        / "Microsoft/Windows/Start Menu/Programs"
    )
    return programs / PRODUCT_NAME / f"{PRODUCT_NAME}.lnk"


def uninstall_entries() -> list[str]:
    import winreg  # Windows only

    names = []
    for view in (winreg.KEY_WOW64_64KEY, winreg.KEY_WOW64_32KEY):
        path = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"
        with winreg.OpenKey(
            winreg.HKEY_LOCAL_MACHINE, path, 0, winreg.KEY_READ | view
        ) as root:
            for index in range(winreg.QueryInfoKey(root)[0]):
                with winreg.OpenKey(root, winreg.EnumKey(root, index)) as key:
                    try:
                        names.append(str(winreg.QueryValueEx(key, "DisplayName")[0]))
                    except OSError:
                        pass
    return names


def camera_server(bits: int) -> str | None:
    """The DLL registered as the Virtual Camera for 32- or 64-bit apps."""
    import winreg  # Windows only

    view = winreg.KEY_WOW64_32KEY if bits == 32 else winreg.KEY_WOW64_64KEY
    path = rf"{CLSID_KEY}\{CAMERA_CLSID}\InprocServer32"
    try:
        with winreg.OpenKey(
            winreg.HKEY_LOCAL_MACHINE, path, 0, winreg.KEY_READ | view
        ) as key:
            return str(winreg.QueryValueEx(key, "")[0])
    except FileNotFoundError:
        return None


def camera_listed(bits: int) -> bool:
    """Whether 32- or 64-bit apps find the camera among the video devices."""
    import winreg  # Windows only

    view = winreg.KEY_WOW64_32KEY if bits == 32 else winreg.KEY_WOW64_64KEY
    path = rf"{CLSID_KEY}\{VIDEO_INPUT_CATEGORY}\Instance\{CAMERA_CLSID}"
    try:
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, path, 0, winreg.KEY_READ | view):
            return True
    except FileNotFoundError:
        return False


def set_camera_server(bits: int, dll: Path | None) -> None:
    """Register `dll` as another installation's camera, or remove it again."""
    import winreg  # Windows only

    view = winreg.KEY_WOW64_32KEY if bits == 32 else winreg.KEY_WOW64_64KEY
    camera = rf"{CLSID_KEY}\{CAMERA_CLSID}"
    if dll is None:
        for path in (rf"{camera}\InprocServer32", camera):
            try:
                winreg.DeleteKeyEx(winreg.HKEY_LOCAL_MACHINE, path, view)
            except FileNotFoundError:
                pass
        return
    with winreg.CreateKeyEx(
        winreg.HKEY_LOCAL_MACHINE,
        rf"{camera}\InprocServer32",
        0,
        winreg.KEY_WRITE | view,
    ) as key:
        winreg.SetValueEx(key, "", 0, winreg.REG_SZ, str(dll))


def diagnostic_print(message: str) -> None:
    """Best effort even on a strict Windows codepage or a closed CI pipe."""
    try:
        encoding = sys.stdout.encoding or "utf-8"
        safe = message.encode(encoding, errors="replace").decode(encoding)
        print(safe, flush=True)
    except (OSError, UnicodeError, ValueError):
        pass


def msi_log_state(log: Path) -> str:
    try:
        return "WRITTEN" if log.stat().st_size else "EMPTY"
    except FileNotFoundError:
        return "ABSENT"
    except OSError:
        return "UNREADABLE"


def msi_log_tail(log: Path) -> None:
    """Read a bounded tail even while Windows Installer still owns the log."""
    diagnostic_print(f"--- {log} (last 80 lines) ---")
    try:
        with log.open("rb") as stream:
            bom = stream.read(2)
            stream.seek(0, 2)
            start = max(0, stream.tell() - 32768)
            stream.seek(start - start % 2)
            data = stream.read()
        encoding = "utf-8-sig"
        if bom in (b"\xff\xfe", b"\xfe\xff"):
            encoding = (
                "utf-16"
                if start == 0
                else ("utf-16-le" if bom == b"\xff\xfe" else "utf-16-be")
            )
        diagnostic_print(
            "\n".join(data.decode(encoding, errors="replace").splitlines()[-80:])
        )
    except OSError as error:
        diagnostic_print(f"MSI log unavailable: {error}")


def run_msi(command: list[str] | str, log: Path) -> int:
    command_line = (
        command if isinstance(command, str) else subprocess.list2cmdline(command)
    )
    diagnostic_print("+ " + command_line)
    timed_out = False
    try:
        code = subprocess.run(command, check=False, timeout=300).returncode
    except subprocess.TimeoutExpired:
        # subprocess.run kills and reaps the direct client before raising.
        # The service-side installer can still own its log; don't wait for it.
        timed_out = True
        code = 124
        diagnostic_print("::error::msiexec timed out after 300 seconds")
    state = msi_log_state(log)
    if timed_out:
        code = {"ABSENT": 121, "EMPTY": 122, "WRITTEN": 124, "UNREADABLE": 125}[state]
        result = f"TIMEOUT_LOG_{state}"
    else:
        result = "SUCCESS" if code in (0, 3010) else "INSTALLER_ERROR"
    summary = f"MSI result={result} log={state} exit={code} path={log}"
    diagnostic_print(summary)
    # The upload must contain evidence even when MSI never created its log.
    try:
        log.with_suffix(".diagnostic.txt").write_text(
            f"+ {command_line}\n{summary}\n", encoding="utf-8"
        )
    except OSError as error:
        diagnostic_print(f"MSI diagnostic artifact unavailable: {error}")
    if code == 0:
        diagnostic_print("msiexec exit code 0: success")
    elif code == 3010:
        diagnostic_print(
            "msiexec exit code 3010: success; restart required (suppressed)"
        )
    else:
        diagnostic_print(f"::error::msiexec exit code {code}")
        msi_log_tail(log)
    return 0 if code in (0, 3010) else code


def _install(msi: Path, root: Path, logs: Path) -> int:
    # msiexec parses PROPERTY="value", not the CRT-style "PROPERTY=value"
    # produced by list2cmdline for a space-containing property argument.
    # Pass the raw Windows command line; shell=False remains in effect.
    command = (
        subprocess.list2cmdline(
            [
                "msiexec",
                "/i",
                str(msi),
                "/qn",
                "/norestart",
                "/l*v!",
                str(logs / "install.log"),
            ]
        )
        + f' INSTALL_ROOT="{root}"'
    )
    return run_msi(
        command,
        logs / "install.log",
    )


def _uninstall(msi: Path, logs: Path) -> int:
    return run_msi(
        [
            "msiexec",
            "/x",
            str(msi),
            "/qn",
            "/norestart",
            "/l*v!",
            str(logs / "uninstall.log"),
        ],
        logs / "uninstall.log",
    )


def _install_failures(root: Path) -> list[str]:
    failures = []
    if not (root / EXECUTABLE).is_file():
        failures.append(f"{root / EXECUTABLE} missing after install")
    if not start_menu_shortcut().is_file():
        failures.append(
            f"Start menu shortcut {start_menu_shortcut()} missing after install"
        )
    if PRODUCT_NAME not in uninstall_entries():
        failures.append(f'"{PRODUCT_NAME}" not listed in Add/Remove Programs')
    return failures


def _uninstall_failures(root: Path) -> list[str]:
    failures = []
    if (root / EXECUTABLE).exists():
        failures.append(f"{root / EXECUTABLE} still present after uninstall")
    if root.exists() and any(root.rglob("*")):
        failures.append(f"{root} not empty after uninstall")
    if start_menu_shortcut().exists():
        failures.append("Start menu shortcut still present after uninstall")
    if PRODUCT_NAME in uninstall_entries():
        failures.append("Add/Remove Programs entry still present after uninstall")
    return failures


def _same_file(registered: str | None, expected: Path) -> bool:
    return registered is not None and registered.lower() == str(expected).lower()


def _camera_install_failures(root: Path) -> list[str]:
    failures = []
    for bits in (32, 64):
        dll = root / CAMERA_DATA / f"obs-virtualcam-module{bits}.dll"
        registered = camera_server(bits)
        if not _same_file(registered, dll):
            failures.append(
                f"{bits}-bit Virtual Camera is {registered} after install, not {dll}"
            )
        if not camera_listed(bits):
            failures.append(f"{bits}-bit apps do not list the Virtual Camera")
    return failures


def _camera_uninstall_failures() -> list[str]:
    failures = []
    for bits in (32, 64):
        registered = camera_server(bits)
        if registered is not None:
            failures.append(
                f"{bits}-bit Virtual Camera still {registered} after uninstall"
            )
        if camera_listed(bits):
            failures.append(f"{bits}-bit apps still list the Virtual Camera")
    return failures


def _other_camera_failures(other: Path, step: str) -> list[str]:
    return [
        f"{step} changed another installation's {bits}-bit Virtual Camera to "
        f"{camera_server(bits)}"
        for bits in (32, 64)
        if not _same_file(camera_server(bits), other)
    ]


def _roundtrip_beside_another_camera(msi: Path, root: Path, logs: Path) -> list[str]:
    """Upstream OBS Studio uses the same CLSID: its camera must survive ours."""
    logs.mkdir(parents=True, exist_ok=True)
    other = root.parent / "other-obs-virtualcam.dll"
    other.touch()
    failures = []
    try:
        for bits in (32, 64):
            set_camera_server(bits, other)
        if _install(msi, root, logs) != 0:
            failures.append("silent MSI install beside another camera failed")
        failures += _other_camera_failures(other, "install")
        if _uninstall(msi, logs) != 0:
            failures.append("silent MSI uninstall beside another camera failed")
        failures += _other_camera_failures(other, "uninstall")
    finally:
        for bits in (32, 64):
            set_camera_server(bits, None)
    return failures


def roundtrip(arguments: argparse.Namespace) -> int:
    msi = Path(arguments.msi).resolve()
    try:
        status = signature_status(msi)
    except RuntimeError as error:
        print(f"::error::{error}")
        return 1
    error = check_signature(status, arguments.require_signature)
    if error:
        print(f"::error::{error}")
        return 1

    root = Path(tempfile.mkdtemp(prefix="obs-msi-")) / "Chosen Dir"
    logs = Path(arguments.log_dir).resolve()
    logs.mkdir(parents=True, exist_ok=True)

    failures = []
    install_code = _install(msi, root, logs)
    if install_code != 0:
        failures.append("silent MSI install failed")
    else:
        failures += _install_failures(root)
        failures += _camera_install_failures(root)

    uninstall_code = _uninstall(msi, logs)
    if uninstall_code != 0:
        failures.append("silent MSI uninstall failed")
    else:
        failures += _uninstall_failures(root)
        failures += _camera_uninstall_failures()

    if not failures:
        failures += _roundtrip_beside_another_camera(msi, root, logs / "other-camera")

    for failure in failures:
        print(f"::error::{failure}")
    if not failures:
        print(f"MSI install/uninstall round trip passed into {root}")
    return install_code or uninstall_code or (1 if failures else 0)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)

    build_parser = commands.add_parser("build", help="cpack -G WIX the BETA MSI")
    build_parser.add_argument("--build-dir", required=True)
    build_parser.add_argument("--config", default="RelWithDebInfo")
    build_parser.set_defaults(func=build)

    sign_parser = commands.add_parser("sign", help="signtool-sign the MSI")
    sign_parser.add_argument("--msi", required=True)
    sign_parser.set_defaults(func=sign)

    roundtrip_parser = commands.add_parser(
        "roundtrip", help="silent install, check, silent uninstall, check"
    )
    roundtrip_parser.add_argument("--msi", required=True)
    roundtrip_parser.add_argument("--log-dir", default="msi-logs")
    roundtrip_parser.add_argument("--require-signature", action="store_true")
    roundtrip_parser.set_defaults(func=roundtrip)

    arguments = parser.parse_args(argv)
    return arguments.func(arguments)


if __name__ == "__main__":
    sys.exit(main())
