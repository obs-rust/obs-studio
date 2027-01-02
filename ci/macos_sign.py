#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""Sign, package and notarize the Linux-built macOS app with Apple's own tools (#7124).

The one macOS job that modifies an artifact. It compiles nothing:

    uv run --no-project ci/macos_sign.py unpack   --artifacts macos-app --work "$RUNNER_TEMP/macos-sign"
    uv run --no-project ci/macos_sign.py sign     --work ... --identity "$IDENT"
    uv run --no-project ci/macos_sign.py dmg      --work ... --identity "$IDENT" --version "$VERSION"
    uv run --no-project ci/macos_sign.py notarize --work ... --identity "$IDENT"
    uv run --no-project ci/macos_sign.py check    --work ... --version "$VERSION" --output pkg

`unpack` verifies each `OBS-Studio-Rust-<arch>.app.tar.gz` against its `.sha256`, extracts it with tar and runs
ci/macos_app_bundle.py verify. `sign` signs every `sign-manifest.json` entry inside-out with `codesign --force
--timestamp --options runtime`, passing `--entitlements <file>` where the manifest lists one and
`--preserve-metadata=entitlements` for the Sparkle and CEF entries, the app last. With a provisioning profile in
MACOS_SIGNING_PROVISIONING_PROFILE it first embeds the profile and the camera extension and signs both with their
own entitlements (ci/macos_camera.py, #7997); without one the app is signed as it was built. `dmg` stages the volume like
.github/scripts/.package.zsh and calls its `create_diskimage` unchanged. `notarize` submits every DMG in
parallel, prints `notarytool log` and fails on anything but Accepted, then staples and runs Gatekeeper.

codesign, hdiutil, notarytool, stapler and spctl only; never rcodesign or another third-party signer.
`--dry-run` prints the commands instead of running them.
"""
from __future__ import annotations

import argparse
import concurrent.futures
import hashlib
import json
import os
import plistlib
import re
import shutil
import subprocess
import sys
from collections.abc import Mapping
from dataclasses import dataclass, replace
from pathlib import Path, PurePosixPath

import macos_app_bundle
import macos_camera

ROOT = Path(__file__).resolve().parent.parent
APP = "OBS-Studio-Rust.app"
BUNDLE_NAME = "OBS-Studio-Rust"
ARCHES = {"arm64": "Apple", "x86_64": "Intel"}
KIND = {"arm64": "apple", "x86_64": "intel"}
KEYCHAIN_PROFILE = "OBS-Codesign-Password"
ENTITLEMENTS = ROOT / "frontend" / "cmake" / "macos" / "entitlements.plist"
EXTENSION_FOLDER = "camera-extension"  # beside the unpacked app, never inside it
SCRIPTS = ROOT / ".github" / "scripts"
APPLESCRIPT = ROOT / "cmake" / "macos" / "resources" / "package.applescript"
PRESERVE = "preserve-entitlements"


class SignError(Exception):
    """A signing precondition or step failed; the message is for the job log."""


@dataclass(frozen=True)
class Entry:
    path: str
    entitlements: str = ""
    options: str = ""


class Runner:
    """Runs commands, or only records them with dry_run (what the tests on Linux read)."""

    def __init__(self, dry_run: bool = False, cwd: Path | None = None) -> None:
        self.dry_run = dry_run
        self.cwd = cwd
        self.commands: list[list[str]] = []

    def run(self, argv: list[str], *, capture: bool = False, check: bool = True, cwd: Path | None = None,
            redact: tuple[str, ...] = ()) -> subprocess.CompletedProcess:
        argv = [str(part) for part in argv]
        self.commands.append(argv)
        shown = ["<redacted>" if part in redact else part for part in argv]
        print("+", " ".join(shown), flush=True)
        if self.dry_run:
            return subprocess.CompletedProcess(argv, 0, "", "")
        return subprocess.run(argv, check=check, cwd=cwd or self.cwd, text=True,
                              stdout=subprocess.PIPE if capture else None)


def load_manifest(path: Path) -> list[Entry]:
    data = json.loads(path.read_text())
    entries = data.get("entries") if isinstance(data, dict) else data
    if not isinstance(entries, list) or not entries:
        raise SignError(f"{path}: sign manifest has no entries")
    return [Entry(str(e["path"]), str(e.get("entitlements") or ""), str(e.get("options") or "")) for e in entries]


def inside_out(entries: list[Entry]) -> list[Entry]:
    """Children before the bundle that holds them, the app (".") last; the manifest order breaks ties."""
    def depth(entry: Entry) -> int:
        return 0 if entry.path in (".", "") else len(PurePosixPath(entry.path).parts)
    return sorted(entries, key=lambda entry: -depth(entry))


def resolve_entitlements(value: str, repo: Path = ROOT) -> Path:
    """The manifest names the file as the Linux build saw it; find the same file in this checkout."""
    path = Path(value)
    if path.is_file():
        return path
    parts = path.parts
    for start in range(len(parts)):
        candidate = repo.joinpath(*parts[start:])
        if candidate.is_file():
            return candidate
    raise SignError(f"entitlements file {value} is not in the checkout")


def read_entitlements(path: Path) -> dict:
    text = path.read_text()
    if "$(" in text:
        raise SignError(f"{path}: entitlements carry an unexpanded build variable ($(...)); Xcode would have filled it in")
    # The repo file starts with an XML comment trick (`<!--?xml ...?-->`) that plistlib cannot read as is.
    text = re.sub(r"<!--\?xml(.*?)\?-->", r"<?xml\1?>", text, count=1, flags=re.S)
    return plistlib.loads(text.encode())


def required_entitlements(repo_file: Path = ENTITLEMENTS) -> dict:
    return read_entitlements(repo_file)


def check_plan(entries: list[Entry], repo: Path = ROOT, required_file: Path = ENTITLEMENTS) -> None:
    """Every refusal that does not need a Mac: run before any codesign call."""
    required = required_entitlements(required_file)
    apps = [entry for entry in entries if entry.path in (".", "")]
    if len(apps) != 1:
        raise SignError("the sign manifest must list the app itself (path '.') exactly once")
    for entry in entries:
        if entry.entitlements:
            read_entitlements(resolve_entitlements(entry.entitlements, repo))
    if not apps[0].entitlements:
        raise SignError("the app entry lists no entitlements; the app would lose " + ", ".join(sorted(required)))
    granted = read_entitlements(resolve_entitlements(apps[0].entitlements, repo))
    missing = sorted(key for key, value in required.items() if granted.get(key) != value)
    if missing:
        raise SignError("the app's entitlements lack required " + ", ".join(missing))


def codesign_argv(identity: str, target: Path, entry: Entry, entitlements: Path | None) -> list[str]:
    argv = ["codesign", "--force", "--timestamp", "--options", "runtime", "--sign", identity]
    if entry.options == PRESERVE:
        argv.append("--preserve-metadata=entitlements")
    elif entitlements is not None:
        argv += ["--entitlements", str(entitlements)]
    return argv + [str(target)]


def sign_plan(app: Path, entries: list[Entry], identity: str, repo: Path = ROOT) -> list[list[str]]:
    plan = []
    for entry in inside_out(entries):
        target = app if entry.path in (".", "") else app / entry.path
        ents = resolve_entitlements(entry.entitlements, repo) if entry.entitlements else None
        plan.append(codesign_argv(identity, target, entry, ents))
    return plan


def main_executable(app: Path) -> Path:
    info = plistlib.loads((app / "Contents" / "Info.plist").read_bytes())
    return app / "Contents" / "MacOS" / info["CFBundleExecutable"]


def app_identifier(app: Path) -> str:
    return str(plistlib.loads((app / "Contents" / "Info.plist").read_bytes())["CFBundleIdentifier"])


def load_camera(app: Path, identity: str, env: Mapping[str, str]) -> macos_camera.Camera | None:
    """The virtual camera's inputs, all checked, or None when no provisioning profile is configured."""
    if not (env.get(macos_camera.APP_PROFILE) or env.get(macos_camera.EXTENSION_PROFILE)):
        print("No provisioning profile is configured: the app ships without the virtual camera extension.", flush=True)
        return None
    extension = next(iter(sorted((app.parent / EXTENSION_FOLDER).glob("*.systemextension"))), None)
    try:
        return macos_camera.load(app_identifier(app), extension, team_of(identity), env)
    except macos_camera.CameraError as error:
        raise SignError(str(error)) from error


def camera_entries(entries: list[Entry], camera: macos_camera.Camera, app_file: Path, extension_file: Path) -> list[Entry]:
    """The manifest plus the extension, with the app's entitlements replaced by the ones its profile grants."""
    swapped = [replace(entry, entitlements=str(app_file)) if entry.path in (".", "") else entry for entry in entries]
    return [*swapped, Entry(camera.extension_path, str(extension_file))]


def signed_entitlements(runner: Runner, target: Path) -> dict:
    shown = runner.run(["codesign", "-d", "--entitlements", ":-", target], capture=True)
    return plistlib.loads(shown.stdout.encode()) if shown.stdout.strip() else {}


def check_signed_camera(runner: Runner, app: Path, camera: macos_camera.Camera) -> None:
    """What only the signed app can show: the extension's entitlements and the certificate each profile trusts."""
    extension = app / camera.extension_path
    if signed_entitlements(runner, extension) != camera.extension_signing.entitlements:
        raise SignError("the signed camera extension does not carry its own entitlements")
    for target, signing in ((app, camera.app), (extension, camera.extension_signing)):
        if signing.profile is None:
            continue
        prefix = app.parent / "signing-certificate"
        runner.run(["codesign", "-d", f"--extract-certificates={prefix}", target])
        if Path(f"{prefix}0").read_bytes() not in signing.profile.certificates:
            raise SignError(f"the provisioning profile of {target.name} does not list the certificate that signed it; "
                            "make the profile again with the current Developer ID certificate")


def sign_app(runner: Runner, app: Path, manifest: Path, identity: str, repo: Path = ROOT,
             env: Mapping[str, str] | None = None) -> None:
    if not identity or identity == "-":
        raise SignError("no Developer ID identity: the release must be signed (docs/macos-signing.md)")
    entries = load_manifest(manifest)
    check_plan(entries, repo)
    camera = load_camera(app, identity, os.environ if env is None else env)
    expected = required_entitlements()
    if camera is not None:
        app_file, extension_file = macos_camera.write_entitlements(camera, app.parent / "entitlements")
        entries = camera_entries(entries, camera, app_file, extension_file)
        check_plan(entries, repo)
        expected = camera.app.entitlements
        if not runner.dry_run:
            macos_camera.embed(camera, app)
    plan = sign_plan(app, entries, identity, repo)
    for argv in plan:
        runner.run(argv)
    runner.run(["codesign", "--verify", "--strict", "--deep", "--verbose=2", app])
    shown = runner.run(["codesign", "-d", "--entitlements", ":-", main_executable(app) if not runner.dry_run else app],
                       capture=True)
    if not runner.dry_run:
        got = plistlib.loads(shown.stdout.encode()) if shown.stdout.strip() else {}
        if got != expected:
            raise SignError(f"the signed main executable's entitlements differ from the ones it was signed with: {got}")
        if camera is not None:
            check_signed_camera(runner, app, camera)
        check_camera(app)


def check_camera(app: Path) -> None:
    """Never ship the install entitlement without its profile, nor half a camera (#7999 M8)."""
    problems = macos_app_bundle.check_camera(app)
    if problems:
        raise SignError("; ".join(problems))


def team_of(identity: str) -> str:
    match = re.search(r"\(([^()]+)\)\s*$", identity)
    if not match:
        raise SignError(f"cannot read the team id out of the identity {identity!r}")
    return match.group(1)


def volume_name(version: str, arch: str) -> str:
    return f"OBS-Studio-Rust {version} ({ARCHES[arch]})"


def dmg_name(version: str, arch: str) -> str:
    return f"obs-studio-rust-{version}-macos-{KIND[arch]}"


def stage_volume(runner: Runner, app: Path, stage: Path) -> None:
    """The staging of .package.zsh:151-157."""
    if not runner.dry_run:
        shutil.rmtree(stage, ignore_errors=True)
        (stage / ".background").mkdir(parents=True)
    runner.run(["cp", ROOT / "cmake/macos/resources/background.tiff", stage / ".background/"])
    runner.run(["cp", ROOT / "cmake/macos/resources/AppIcon.icns", stage / ".VolumeIcon.icns"])
    runner.run(["ln", "-s", "/Applications", stage / "Applications"])
    runner.run(["ditto", app, stage / APP])


def create_diskimage_argv(volume: str, output: str) -> list[str]:
    script = f"fpath=({SCRIPTS / 'utils.zsh'} $fpath); autoload -Uz create_diskimage; create_diskimage obs-studio {volume!r} {output!r}"
    return ["zsh", "--no-rcs", "--errexit", "--pipefail", "-c", script]


def make_dmg(runner: Runner, workdir: Path, arch: str, identity: str, version: str) -> Path:
    app = workdir / arch / APP
    stage = workdir / arch / "dmg" / "obs-studio"
    out = stage.parent
    stage_volume(runner, app, stage)
    if not runner.dry_run:
        text = APPLESCRIPT.read_text().replace("@OBS_MACOS_BUNDLE_NAME@", BUNDLE_NAME)
        (out / "package.applescript").write_text(text)
    name = dmg_name(version, arch)
    runner.run(create_diskimage_argv(volume_name(version, arch), name), cwd=out)
    dmg = out / f"{name}.dmg"
    runner.run(["codesign", "--timestamp", "--sign", identity, dmg])
    return dmg


def submission_id(output: str) -> str:
    try:
        return str(json.loads(output)["id"])
    except (ValueError, KeyError, TypeError):
        return ""


def notarize_one(runner: Runner, dmg: Path) -> None:
    result = runner.run(["xcrun", "notarytool", "submit", dmg, "--keychain-profile", KEYCHAIN_PROFILE, "--wait",
                         "--output-format", "json"], capture=True, check=False)
    print(result.stdout, flush=True)
    status = ""
    try:
        status = str(json.loads(result.stdout).get("status", ""))
    except (ValueError, AttributeError):
        pass
    if result.returncode != 0 or status != "Accepted":
        sid = submission_id(result.stdout)
        if sid:
            runner.run(["xcrun", "notarytool", "log", sid, "--keychain-profile", KEYCHAIN_PROFILE], check=False)
        raise SignError(f"notarization of {dmg.name} failed (status {status or 'unknown'}, submission {sid or 'unknown'})")


def notarize(runner: Runner, dmgs: dict[str, Path], identity: str, env: dict[str, str] | None = None) -> None:
    env = os.environ if env is None else env
    user, password = env.get("MACOS_NOTARIZATION_USERNAME", ""), env.get("MACOS_NOTARIZATION_PASSWORD", "")
    if not (user and password):
        raise SignError("notarization needs MACOS_NOTARIZATION_USERNAME and MACOS_NOTARIZATION_PASSWORD")
    runner.run(["xcrun", "notarytool", "store-credentials", KEYCHAIN_PROFILE, "--apple-id", user,
                "--team-id", team_of(identity), "--password", password], redact=(password,))
    failures = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, len(dmgs))) as pool:
        futures = {pool.submit(notarize_one, runner, dmg): arch for arch, dmg in dmgs.items()}
        for future in concurrent.futures.as_completed(futures):
            try:
                future.result()
            except SignError as error:
                failures.append(str(error))
    if failures:
        raise SignError("; ".join(failures))
    for arch, dmg in dmgs.items():
        runner.run(["xcrun", "stapler", "staple", dmg])
        runner.run(["xcrun", "stapler", "validate", dmg])
        runner.run(["spctl", "--assess", "--type", "open", "--context", "context:primary-signature", "-vv", dmg])
        runner.run(["spctl", "--assess", "--type", "execute", "-vv", dmg.parent.parent / APP])


def check_digest(archive: Path) -> None:
    want = Path(f"{archive}.sha256").read_text().split()[0]
    got = hashlib.sha256(archive.read_bytes()).hexdigest()
    if want != got:
        raise SignError(f"{archive.name}: sha256 is {got}, the artifact says {want}")


def unpack(runner: Runner, artifacts: Path, workdir: Path) -> list[str]:
    archives = sorted(artifacts.rglob("OBS-Studio-Rust-*.app.tar.gz"))
    if not archives:
        raise SignError(f"no OBS-Studio-Rust-<arch>.app.tar.gz under {artifacts}")
    arches = []
    for archive in archives:
        arch = archive.name.removeprefix("OBS-Studio-Rust-").removesuffix(".app.tar.gz")
        if arch not in ARCHES:
            raise SignError(f"unknown architecture in {archive.name}")
        check_digest(archive)
        target = workdir / arch
        if not runner.dry_run:
            shutil.rmtree(target, ignore_errors=True)
            target.mkdir(parents=True)
        runner.run(["tar", "-xzf", archive, "-C", target])
        extension = archive.with_name(f"OBS-Studio-Rust-{arch}.systemextension.tar.gz")
        if extension.exists():
            check_digest(extension)
            if not runner.dry_run:
                (target / EXTENSION_FOLDER).mkdir()
            runner.run(["tar", "-xzf", extension, "-C", target / EXTENSION_FOLDER])
        manifest = archive.parent / "sign-manifest.json"
        if not runner.dry_run:
            shutil.copy2(manifest, target / "sign-manifest.json")
        runner.run(["uv", "run", "--no-project", ROOT / "ci" / "macos_app_bundle.py", "verify", target / APP,
                    "--arch", arch, "--inventory", ROOT / "ci" / "fixtures" / f"macos-app-inventory-{arch}.json",
                    "--sign-manifest", target / "sign-manifest.json"])
        arches.append(arch)
    return arches


def present(workdir: Path) -> list[str]:
    return sorted(arch for arch in ARCHES if (workdir / arch / APP).exists())


def check_dmg(runner: Runner, dmg: Path, arch: str, version: str, mount: Path) -> None:
    """The volume name and, for arm64, --version (release-rust.yaml's former Collect and verify)."""
    runner.run(["hdiutil", "attach", "-nobrowse", "-readonly", "-mountpoint", mount, dmg])
    try:
        info = runner.run(["diskutil", "info", "-plist", mount], capture=True)
        if not runner.dry_run:
            volume = plistlib.loads(info.stdout.encode())["VolumeName"]
            if not volume.startswith(f"OBS-Studio-Rust {version} "):
                raise SignError(f"DMG volume is {volume!r}")
            check_camera(mount / APP)
        if arch == "arm64":
            shown = runner.run([mount / APP / "Contents/MacOS/OBS-Studio-Rust", "--version"], capture=True)
            want = f"OBS-Studio-Rust {version} (based on OBS "
            if not runner.dry_run and not shown.stdout.startswith(want):
                raise SignError(f"unexpected --version: {shown.stdout.strip()} (want {want}...)")
    finally:
        runner.run(["hdiutil", "detach", mount, "-force"], check=False)


def parse(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--dry-run", action="store_true")
    sub = parser.add_subparsers(dest="command", required=True)
    for name in ("unpack", "sign", "dmg", "notarize", "check"):
        command = sub.add_parser(name)
        command.add_argument("--work", type=Path, required=True)
        if name == "unpack":
            command.add_argument("--artifacts", type=Path, required=True)
        if name in ("sign", "dmg", "notarize"):
            command.add_argument("--identity", default=os.environ.get("CODESIGN_IDENT", ""))
        if name in ("dmg", "check"):
            command.add_argument("--version", required=True)
        if name == "check":
            command.add_argument("--output", type=Path, required=True)
    return parser.parse_args(argv)


def command_sign(runner: Runner, args: argparse.Namespace) -> None:
    for arch in present(args.work):
        sign_app(runner, args.work / arch / APP, args.work / arch / "sign-manifest.json", args.identity)


def command_dmg(runner: Runner, args: argparse.Namespace) -> None:
    for arch in present(args.work):
        make_dmg(runner, args.work, arch, args.identity, args.version)


def command_notarize(runner: Runner, args: argparse.Namespace) -> None:
    dmgs = {arch: next((args.work / arch / "dmg").glob("*.dmg")) for arch in present(args.work)}
    notarize(runner, dmgs, args.identity)


def command_check(runner: Runner, args: argparse.Namespace) -> None:
    args.output.mkdir(parents=True, exist_ok=True)
    for arch in present(args.work):
        dmg = next((args.work / arch / "dmg").glob("*.dmg"))
        check_dmg(runner, dmg, arch, args.version, args.work / f"mount-{arch}")
        shutil.copy2(dmg, args.output / f"OBS-Studio-Rust-{args.version}-macos-{arch}.dmg")


COMMANDS = {
    "unpack": lambda runner, args: unpack(runner, args.artifacts, args.work),
    "sign": command_sign,
    "dmg": command_dmg,
    "notarize": command_notarize,
    "check": command_check,
}


def main(argv: list[str]) -> int:
    args = parse(argv)
    try:
        COMMANDS[args.command](Runner(dry_run=args.dry_run), args)
    except SignError as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    except subprocess.CalledProcessError as error:
        print(f"::error::{' '.join(map(str, error.cmd))} exited {error.returncode}", file=sys.stderr)
        return 1
    return 0



if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
