"""The macOS virtual camera's signing inputs: provisioning profiles, entitlements and the extension (#7997).

The camera is a CMIO system extension. An app may install one only with the restricted entitlement
com.apple.developer.system-extension.install, and macOS refuses to launch a Developer ID app that carries it
without an embedded profile that grants it. So ci/macos_sign.py adds the extension, the entitlement and the
profile together, and only when the profile is configured; without one the app is signed as it always was.

Nothing here runs a command, so all of it is tested on Linux (ci/test_macos_camera.py).
"""
from __future__ import annotations

import base64
import binascii
import datetime
import plistlib
import re
import shutil
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path
from xml.parsers.expat import ExpatError

import macos_app_bundle as bundle

ROOT = Path(__file__).resolve().parent.parent
APP_PROFILE = "MACOS_SIGNING_PROVISIONING_PROFILE"
EXTENSION_PROFILE = "MACOS_SIGNING_EXTENSION_PROVISIONING_PROFILE"
APP_TEMPLATE = ROOT / "frontend" / "cmake" / "macos" / "entitlements-extension.plist"
EXTENSION_TEMPLATE = ROOT / "plugins/mac-virtualcam/src/camera-extension/cmake/macos/entitlements.plist"
APPLICATION_IDENTIFIER = "com.apple.application-identifier"
TEAM_IDENTIFIER = "com.apple.developer.team-identifier"
TEAM_PREFIX = "$(TeamIdentifierPrefix)"


class CameraError(Exception):
    """A profile or the extension cannot be used; the message is for the job log and quotes no profile content."""


@dataclass(frozen=True)
class Profile:
    """What the signing job needs from a .provisionprofile."""

    raw: bytes
    teams: tuple[str, ...]
    application_identifier: str
    installs_extensions: bool
    all_devices: bool
    expires: datetime.datetime
    certificates: tuple[bytes, ...]


@dataclass(frozen=True)
class Signing:
    """One bundle's share: the profile it embeds (if any) and the entitlements it is signed with."""

    profile: Profile | None
    entitlements: dict[str, object]


@dataclass(frozen=True)
class Camera:
    """A checked set of inputs; building one is the only way to get the entitlement into an app."""

    extension: Path
    extension_path: str
    app: Signing
    extension_signing: Signing
    team: str


def parse_profile(encoded: str, label: str) -> Profile:
    """Read a base64 .provisionprofile: a CMS envelope that holds the property list as plain XML."""
    try:
        raw = base64.b64decode("".join(encoded.split()), validate=True)
    except (binascii.Error, ValueError) as error:
        raise CameraError(f"{label} is not base64") from error
    match = re.search(rb"<\?xml.*?</plist>", raw, re.S)
    if not match:
        raise CameraError(f"{label} holds no property list; it must be the base64 of a .provisionprofile file")
    try:
        data = plistlib.loads(match.group(0))
    except (plistlib.InvalidFileException, ExpatError, ValueError) as error:
        raise CameraError(f"{label} holds a property list that cannot be read") from error
    if not isinstance(data, dict):
        raise CameraError(f"{label} holds no dictionary")
    granted = data.get("Entitlements")
    granted = granted if isinstance(granted, dict) else {}
    expires = data.get("ExpirationDate")
    if not isinstance(expires, datetime.datetime):
        raise CameraError(f"{label} has no expiration date")
    return Profile(
        raw=raw,
        teams=tuple(str(team) for team in data.get("TeamIdentifier") or ()),
        application_identifier=str(granted.get(APPLICATION_IDENTIFIER) or ""),
        installs_extensions=granted.get(bundle.INSTALL_ENTITLEMENT) is True,
        all_devices=data.get("ProvisionsAllDevices") is True,
        expires=expires,
        certificates=tuple(bytes(item) for item in data.get("DeveloperCertificates") or ()),
    )


def check_profile(profile: Profile, label: str, team: str, bundle_id: str, now: datetime.datetime) -> None:
    """Refuse a profile macOS would not accept for this bundle, before anything is signed."""
    if team not in profile.teams:
        raise CameraError(f"{label} belongs to another team than the signing identity")
    # The App ID prefix is the team, or an older seed of the same account; the rest must name the bundle exactly.
    _, _, identifier = profile.application_identifier.partition(".")
    if identifier != bundle_id:
        raise CameraError(f"{label} is not for the App ID {bundle_id}")
    if not profile.all_devices:
        raise CameraError(f"{label} is not a Developer ID profile: it is limited to registered devices")
    if profile.expires <= now:
        raise CameraError(f"{label} has expired")
    if not profile.certificates:
        raise CameraError(f"{label} names no signing certificate")


def fill_entitlements(template: Path, team: str, app_id: str, profile: Profile | None) -> dict[str, object]:
    """The template with the build variables Xcode would fill in, plus the identity keys a profile is matched by."""
    text = template.read_text().replace(TEAM_PREFIX, f"{team}.").replace("@OBS_MACOS_BUNDLE_ID@", app_id)
    if "$(" in text or "@OBS_" in text:
        raise CameraError(f"{template}: an unknown build variable is left in the entitlements")
    # The repo files start with an XML comment trick (`<!--?xml ...?-->`) that plistlib cannot read as is.
    text = re.sub(r"<!--\?xml(.*?)\?-->", r"<?xml\1?>", text, count=1, flags=re.S)
    filled: dict[str, object] = plistlib.loads(text.encode())
    if profile is not None:
        filled[APPLICATION_IDENTIFIER] = profile.application_identifier
        filled[TEAM_IDENTIFIER] = team
    return filled


def load(app_id: str, extension: Path | None, team: str, env: Mapping[str, str],
         now: datetime.datetime | None = None) -> Camera | None:
    """The camera's signing inputs, or None when no profile is configured (the app then ships without a camera)."""
    now = now or datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None)
    app_secret, extension_secret = env.get(APP_PROFILE, "").strip(), env.get(EXTENSION_PROFILE, "").strip()
    if not app_secret:
        if extension_secret:
            raise CameraError(f"{EXTENSION_PROFILE} is set without {APP_PROFILE}: the app could not install the extension")
        return None
    app_profile = parse_profile(app_secret, APP_PROFILE)
    check_profile(app_profile, APP_PROFILE, team, app_id, now)
    if not app_profile.installs_extensions:
        raise CameraError(f"{APP_PROFILE} does not grant {bundle.INSTALL_ENTITLEMENT}: enable the System Extension "
                          "capability on the App ID and make the profile again")
    extension_id = app_id + bundle.EXTENSION_SUFFIX
    # Optional: the sandbox and an app group with the team prefix are unrestricted entitlements (Apple TN3125), and
    # upstream OBS ships its extension without a profile of its own.
    extension_profile = None
    if extension_secret:
        extension_profile = parse_profile(extension_secret, EXTENSION_PROFILE)
        check_profile(extension_profile, EXTENSION_PROFILE, team, extension_id, now)
    if extension is None or not extension.is_dir():
        raise CameraError(f"{APP_PROFILE} is set but the build delivered no camera extension to embed")
    problems = bundle.check_extension(extension, app_id, signed=False)
    if problems:
        raise CameraError("the camera extension is not usable: " + "; ".join(problems))
    return Camera(
        extension=extension,
        extension_path=f"{bundle.EXTENSIONS_DIR}/{extension_id}.systemextension",
        app=Signing(app_profile, fill_entitlements(APP_TEMPLATE, team, app_id, app_profile)),
        extension_signing=Signing(extension_profile,
                                  fill_entitlements(EXTENSION_TEMPLATE, team, app_id, extension_profile)),
        team=team,
    )


def embed(camera: Camera, app: Path) -> None:
    """Put the extension and the profiles into the unsigned app; signing comes after."""
    shutil.rmtree(app / bundle.EXTENSIONS_DIR, ignore_errors=True)
    target = app / camera.extension_path
    shutil.copytree(camera.extension, target, symlinks=True)
    info = target / "Contents" / "Info.plist"
    # Xcode fills the team prefix in while it signs; the Linux build has no team, so it is still a variable here.
    text = info.read_text().replace(TEAM_PREFIX, f"{camera.team}.")
    if "$(" in text:
        raise CameraError("the camera extension's Info.plist has an unknown build variable")
    info.write_text(text)
    for root, signing in ((app, camera.app), (target, camera.extension_signing)):
        if signing.profile is not None:
            (root / bundle.PROFILE).write_bytes(signing.profile.raw)


def write_entitlements(camera: Camera, directory: Path) -> tuple[Path, Path]:
    """The filled-in entitlements as files for codesign: the app's and the extension's."""
    directory.mkdir(parents=True, exist_ok=True)
    app, extension = directory / "app.entitlements", directory / "camera-extension.entitlements"
    app.write_bytes(plistlib.dumps(camera.app.entitlements))
    extension.write_bytes(plistlib.dumps(camera.extension_signing.entitlements))
    return app, extension
