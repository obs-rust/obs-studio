---
type: concept
title: Headless GUI runs need a private desktop session
description: Use ci/run_obs_headless.py to give OBS its own display, session bus and configuration; an invisible Xvfb window can still put a tray icon on the real desktop.
sources: ["#7131", "#7137", "build-aux/appimage/test-appimage.sh", "ci/test_run_obs_headless.py"]
status: active
---

# Headless GUI runs need a private desktop session

Never launch the OBS GUI headless against the user's session D-Bus or config.
Use the helper for ad-hoc runs of a binary or an AppImage:

```sh
uv run ci/run_obs_headless.py --timeout 30 /path/to/OBS-Studio-Rust.AppImage -- --verbose
```

It allocates a free Xvfb display, starts a private session bus, and creates
private temporary config and runtime directories. It prints those locations
and the bus address. OBS receives `--multi --disable-shutdown-check`; extra
arguments follow `--`. The helper stops its process groups and reaps OBS,
Xvfb and D-Bus on normal exit, timeout (status 124), SIGINT, SIGTERM or SIGHUP.
Xvfb and dbus-daemon must be installed. SIGKILL cannot run cleanup.

For an intentional saved-profile test, pass `--profile /path/to/config-root`
(the directory containing `obs-studio/`). This explicitly allows OBS to modify
that config. The runtime directory, session bus and display remain private;
only the supplied config directory is retained after exit. Without `--profile`,
the temporary profile is removed, so save any evidence before the run ends.

In the incident tracked by #7131, an agent started a nightly AppImage with
`Xvfb :77` and `QT_QPA_PLATFORM=xcb DISPLAY=:77`, retaining the maintainer's
session bus and real profile. The window was invisible, but its tray icon
appeared in the maintainer's Plasma panel; tray Show targeted the invisible
window. It also held the single-instance lock and shared the user's profile.
Changing DISPLAY alone does not isolate a GUI session.

The existing AppImage acceptance harness scrubs the caller's GUI and media
session variables and creates a private D-Bus session. This helper reuses that
pattern, keeping dbus-daemon in the foreground so it can be reaped directly.
`ci/test_run_obs_headless.py` checks the child's environment and owned PIDs
with injected service executables, without requiring OBS or Xvfb. It runs
through the existing `ci/test_*.py` discovery in `./lint`.

A general text lint cannot establish whether a display launch inherits a bus:
scripts can create it in wrappers or across several commands. The process
regression test enforces the helper's behavior; use this helper when adding
headless GUI runs instead of copying a DISPLAY-only command.
