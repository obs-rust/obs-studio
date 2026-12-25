#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.10"
# dependencies = ["websockets", "python-xlib"]
# ///
"""Regression for #7893: F2 in an empty Filters list must not crash OBS.

    uv run test/filters_rename_empty_list.py /absolute/path/to/obs-or-AppRun

F2 (`actionRenameFilter`) calls `OBSBasicFilters::EditItem()` with the
focused list's `currentItem()`, which is null when the list is empty
(upstream obsproject/obs-studio#14379). Needs `Xvfb`. Starts OBS on its own
display with a fresh profile and obs-websocket on, adds a Color source, opens
its Filters dialog (`OpenInputFiltersDialog`), clicks into the empty effect
filter list and presses F2 through XTest. Then it asks OBS for its version on
the same connection: a crashed OBS has closed it (the AppImage's AppRun
restarts a crashed OBS under gdb, so the process alone proves nothing).

A standalone developer harness with no caller in the tree, like
`video_init_failure.py`: PR CI does not build the app. Exit 0 = OBS survived,
1 = OBS crashed, 2 = the setup failed.
"""

from __future__ import annotations

import asyncio
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from Xlib import X, XK, display as xdisplay
from Xlib.ext import xtest

# The Tier 4 suite's obs-websocket client, loaded by path.
_OBSWS = Path(__file__).resolve().parent / "websocket-tier4" / "obsws.py"
_spec = importlib.util.spec_from_file_location("obsws", _OBSWS)
obsws = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(obsws)
ObsWsClient = obsws.ObsWsClient

DISPLAY = ":97"
PORT = 4497
APP_FLAGS = ["--multi", "--disable-shutdown-check", "--disable-updater",
             "--disable-missing-files-check"]


def write_profile(home: Path) -> None:
    cfg = home / ".config" / "obs-studio"
    ws = cfg / "plugin_config" / "obs-websocket"
    ws.mkdir(parents=True)
    (ws / "config.json").write_text(json.dumps({
        "first_load": False, "server_enabled": True, "server_port": PORT,
        "alerts_enabled": False, "auth_required": False}))
    (cfg / "global.ini").write_text("[General]\nFirstRun=true\n")
    (cfg / "user.ini").write_text("[General]\nFirstRun=true\nConfirmOnExit=false\n")


def find_window(win, title: str):
    try:
        name = win.get_wm_name()
    except Exception:
        name = None
    if name and title in str(name):
        return win
    for child in win.query_tree().children:
        found = find_window(child, title)
        if found is not None:
            return found
    return None


async def connect(app: subprocess.Popen) -> ObsWsClient:
    deadline = time.time() + 120
    while True:
        try:
            client = ObsWsClient(f"ws://127.0.0.1:{PORT}")
            await client.connect()
            await client.identify(event_subscriptions=0)
            await client.wait_op(2)
            return client
        except Exception:
            if time.time() > deadline or app.poll() is not None:
                raise RuntimeError("obs-websocket did not come up")
            await asyncio.sleep(1)


async def status(client: ObsWsClient, request: str, data=None) -> dict:
    reply = await client.request(request, data, timeout=10.0)
    return reply["d"]


async def run(app: subprocess.Popen) -> int:
    client = await connect(app)
    scene = (await status(client, "GetCurrentProgramScene"))[
        "responseData"]["currentProgramSceneName"]
    steps = [
        ("CreateInput", {"sceneName": scene, "inputName": "Color",
                         "inputKind": "color_source_v3", "inputSettings": {}}),
        ("OpenInputFiltersDialog", {"inputName": "Color"}),
    ]
    for request, data in steps:
        reply = await status(client, request, data)
        if not reply["requestStatus"]["result"]:
            print(f"SETUP: {request} failed: {reply['requestStatus']}")
            return 2
    filters = (await status(client, "GetSourceFilterList",
                            {"sourceName": "Color"}))["responseData"]["filters"]
    if filters:
        print(f"SETUP: the source has filters: {filters}")
        return 2

    dpy = xdisplay.Display(DISPLAY)
    dialog = None
    for _ in range(40):
        dialog = find_window(dpy.screen().root, "Filters for 'Color'")
        if dialog is not None:
            break
        await asyncio.sleep(0.25)
    if dialog is None:
        print("SETUP: no Filters dialog window")
        return 2
    await asyncio.sleep(1)

    # Click into the empty effect filter list (the left column) so it has
    # focus, then press F2.
    geo = dialog.get_geometry()
    origin = dialog.translate_coords(dpy.screen().root, 0, 0)
    x = -origin.x + geo.width * 15 // 100
    y = -origin.y + geo.height * 40 // 100
    xtest.fake_input(dpy, X.MotionNotify, x=x, y=y)
    xtest.fake_input(dpy, X.ButtonPress, 1)
    xtest.fake_input(dpy, X.ButtonRelease, 1)
    dpy.sync()
    await asyncio.sleep(0.5)
    f2 = dpy.keysym_to_keycode(XK.string_to_keysym("F2"))
    xtest.fake_input(dpy, X.KeyPress, f2)
    xtest.fake_input(dpy, X.KeyRelease, f2)
    dpy.sync()
    await asyncio.sleep(2)

    try:
        version = (await status(client, "GetVersion"))["responseData"]
    except Exception as exc:  # the connection closed: OBS died
        print(f"FAIL: OBS crashed on F2 in an empty Filters list ({exc!r})")
        return 1
    print(f"PASS: F2 in an empty Filters list leaves OBS running "
          f"(OBS {version.get('obsVersion')})")
    return 0


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(__doc__)
        return 2
    app_bin = argv[1]
    home = Path(tempfile.mkdtemp(prefix="filters-f2-"))
    write_profile(home)
    xvfb = subprocess.Popen(["Xvfb", DISPLAY, "-screen", "0", "1920x1080x24",
                             "-nolisten", "tcp"])
    time.sleep(1.5)
    env = dict(os.environ, HOME=str(home), DISPLAY=DISPLAY,
               QT_QPA_PLATFORM="xcb", APPIMAGE_EXTRACT_AND_RUN="1")
    for var in ("WAYLAND_DISPLAY", "XDG_CONFIG_HOME", "XDG_DATA_HOME",
                "XDG_CACHE_HOME"):
        env.pop(var, None)
    log = open(home / "obs.log", "w")
    app = subprocess.Popen([app_bin, *APP_FLAGS], env=env, cwd=home,
                           stdout=log, stderr=subprocess.STDOUT,
                           start_new_session=True)
    try:
        return asyncio.run(run(app))
    except RuntimeError as exc:
        print(f"SETUP: {exc}")
        return 2
    finally:
        if app.poll() is None:
            os.killpg(app.pid, 15)
            try:
                app.wait(30)
            except subprocess.TimeoutExpired:
                os.killpg(app.pid, 9)
        xvfb.terminate()
        xvfb.wait()
        log.close()
        if os.environ.get("KEEP_PROFILE"):
            print(f"log: {home / 'obs.log'}")
        else:
            shutil.rmtree(home, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
