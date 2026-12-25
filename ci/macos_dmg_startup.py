#!/usr/bin/env -S uv run --script
"""Install and verify the DMG, then run the unchanged four startup modes."""

import os
import platform
import plistlib
import re
import subprocess
from pathlib import Path


def run(*args):
    subprocess.run([str(arg) for arg in args], check=True)


def verify_notarization(dmg, app):
    """Gatekeeper's own verdict on what a user downloads (#2424).

    Required where the release credentials exist (OBS_MACOS_REQUIRE_NOTARIZATION=1);
    a fork's unsigned DMG skips it.
    """
    if os.environ.get("OBS_MACOS_REQUIRE_NOTARIZATION") != "1":
        return
    run("xcrun", "stapler", "validate", dmg)
    run("spctl", "--assess", "--type", "open", "--context", "context:primary-signature", "-vv", dmg)
    run("spctl", "--assess", "--type", "execute", "-vv", app)


def verify_codesign(app):
    """Strict where the bundle is sealed or must be: every signed release, and every Xcode build.

    A Linux-built app that nobody signed has link-time signatures and no seal (#7104, rule 7), so
    `codesign` can only report on it; macOS checks these signatures itself when the app starts.
    """
    sealed = (app / "Contents/_CodeSignature/CodeResources").is_file()
    if sealed or os.environ.get("OBS_MACOS_REQUIRE_NOTARIZATION") == "1":
        run("codesign", "--verify", "--deep", "--strict", app)
    else:
        print(
            "codesign: this check only reports, a failure below does not fail the job: nobody signed this app, "
            "so it has link-time signatures and no seal (#7104, rule 7)",
            flush=True,
        )
        subprocess.run(["codesign", "--verify", "--deep", "--strict", str(app)], check=False)


def main():
    target, version = os.environ["TARGET"], os.environ["VERSION"]
    if platform.machine() != target:
        raise RuntimeError("runtime runner is not the package architecture")
    root = Path(os.environ["RUNNER_TEMP"]) / f"obs-macos-{target}"
    mount = Path(os.environ["RUNNER_TEMP"]) / f"obs-macos-mount-{target}"
    root.mkdir()
    mount.mkdir()
    dmg = Path("macos-package") / f"OBS-Studio-Rust-{version}-macos-{target}.dmg"
    run("hdiutil", "attach", "-nobrowse", "-readonly", "-mountpoint", mount, dmg)
    try:
        app = root / "OBS-Studio-Rust.app"
        run("ditto", mount / app.name, app)
        gui_binary = app / "Contents/MacOS/OBS-Studio-Rust"
        run("lipo", gui_binary, "-verify_arch", target)
        mcp_bridge = app / "Contents/MacOS/obs-studio-rust-cli"
        mcp_plugin = app / "Contents/PlugIns/obs-mcp.plugin"
        if not mcp_bridge.is_file():
            raise RuntimeError(f"missing packaged MCP attach bridge: {mcp_bridge}")
        if os.path.samefile(gui_binary, mcp_bridge):
            raise RuntimeError("packaged MCP attach bridge aliases the main GUI executable")
        if not mcp_plugin.exists():
            raise RuntimeError(f"missing packaged MCP plugin: {mcp_plugin}")
        run("lipo", mcp_bridge, "-verify_arch", target)
        verify_codesign(app)
        run("codesign", "-dvv", app)
        verify_notarization(dmg, app)
        run("uv", "run", "--no-project", "ci/app_identity_check.py", "bundle", app)
        with (app / "Contents/Info.plist").open("rb") as source:
            plist = plistlib.load(source)
        if plist["CFBundleShortVersionString"] != version.split("-")[0]:
            raise RuntimeError("bundle short version mismatch")
        build = plist["CFBundleVersion"]
        if "-beta." in version:
            stamp = version.rsplit(".", 1)[1]
            expected = f"{stamp[:4]}.{int(stamp[4:6])}.{int(stamp[6:8])}"
            valid = build == expected
        else:
            valid = re.fullmatch(r"20[0-9]{2}\.[1-9][0-9]?\.[1-9][0-9]?", build)
        if not valid or plist["OBSStudioRustVersion"] != version:
            raise RuntimeError("bundle build/product version mismatch")
        if vst3_probe := os.environ.get("OBS_VST3_PACKAGE_TEST"):
            run(
                "uv", "run", "--no-project", "ci/vst3_package_probe.py",
                "--app", app / "Contents/MacOS/OBS-Studio-Rust",
                "--archive", vst3_probe,
            )
        run("uv", "sync", "--script", "test/packaged-startup.py", "--locked")
        for mode in ("fresh", "migrate-default", "migrate-custom", "existing"):
            run(
                "uv",
                "run",
                "--no-project",
                "--locked",
                "test/packaged-startup.py",
                "--app",
                app,
                "--config-dir",
                Path.home() / "Library/Application Support/obs-studio-rust",
                "--platform",
                "macos",
                "--config-mode",
                mode,
            )
    finally:
        subprocess.run(["hdiutil", "detach", str(mount), "-force"], check=False)


if __name__ == "__main__":
    main()
