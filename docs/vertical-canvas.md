# Built-in Customizable Vertical Canvas

OBS-Studio-Rust includes a first-class, built-in **Portrait / Landscape Companion Canvas**
(`Docks → Portrait / Landscape Canvas`) for creating native **9:16 vertical content**
(Shorts, TikTok, Reels, YouTube Vertical Live) alongside your **16:9 horizontal** stream
or recording — with zero third-party plug-ins required ([#7468](https://github.com/obs-rust/obs-studio/issues/7468)).

## Dual-Canvas Workspace & Independent Vertical Composition

Switch the companion canvas between **Mirror Main Canvas** (`Fill` / `Fit` center-crop,
default for existing profiles) and **Independent Vertical Scenes** without losing your
saved vertical scenes:

- **Separate Vertical Scenes & Sources ([#7471](https://github.com/obs-rust/obs-studio/issues/7471)):**
  Vertical scenes live on the companion `obs_canvas_t` and stay completely isolated from
  Main's `Scenes` list while persisting automatically inside your OBS scene collection.
- **Share existing sources without double-capture:** Reuse your Main Facecam, Gameplay
  Capture, or Browser sources directly in vertical scenes with independent crops,
  positions, sizes, and visibility — without duplicating hardware capture handles or
  double-mixing audio — alongside vertical-only overlays (chat boxes, alerts, headers).
- **Optional Main ↔ Vertical scene linking:** Link any Main scene to a Vertical scene
  (marked with a `🔗` badge) and enable **Link vertical scenes to main** so switching
  Main scenes automatically switches the paired vertical layout.
- **Interactive 9:16 Preview Editing & Hotkeys ([#7472](https://github.com/obs-rust/obs-studio/issues/7472)):**
  Click-select, drag, resize with 8 transform handles, Alt-crop, rotate, snap to edges
  and center guides, open right-click Transform menus, and Undo/Redo (`Undo.Transform`)
  directly inside the 9:16 vertical preview without affecting Main. Reorder, toggle
  visibility/locks, and group vertical sources in a dedicated canvas-scoped `SourceTree`,
  and bind `OBSBasic.CompanionCanvas.*` hotkeys for vertical scene switching, recording,
  and streaming.

![OBS-Studio-Rust dual-canvas workspace showing 16:9 Main Canvas beside the 9:16 Vertical Canvas with independent vertical scenes, shared and vertical-only sources, link badges, interactive red transform handles, Vertical Canvas Settings dialog, and dual Main and Vertical status bar indicators](images/vertical-canvas-workspace.jpg)

## Independent Vertical Recording, RTMP/RTMPS Streaming & Linked Triggers

Control vertical outputs independently or link them to your horizontal workflow
([#7469](https://github.com/obs-rust/obs-studio/issues/7469),
[#7470](https://github.com/obs-rust/obs-studio/issues/7470)):

- **Independent output controls:** Start and stop **Vertical Recording** and **Vertical
  Streaming (RTMP/RTMPS)** directly from the dock, with distinct **Main** and **Vertical:**
  `LIVE` / `REC` timers and indicators in the status bar.
- **Linked automation triggers:**
  - *Record companion when streaming main* — automatically capture a ready-to-publish
    vertical recording every time you go live horizontally.
  - *Record companion when recording main* — record paired `_portrait.<ext>` (or
    `_landscape.<ext>`) cuts alongside Main recordings with pause/unpause and auto-remux.
  - *Stream companion when streaming main* — go live simultaneously to a vertical RTMP/RTMPS
    endpoint when Main starts streaming.
  - Ownership-aware stopping ensures a manually started vertical recording or stream
    continues uninterrupted if a Main stream or recording stops.
- **Per-canvas settings dialog (`⚙`):** Configure companion canvas resolution overrides
  (e.g., `1080×1920`, `720×1280`, `1080×1080`, or automatic swap), independent recording
  encoder, bitrate, container format, and save directory (defaulting to *Inherit from
  Main*), plus independent RTMP/RTMPS server URL, stream key, encoder, bitrate, and audio
  track selection.
- **Strict fault isolation:** Encoder, path, or RTMP failures on the vertical canvas report
  clear vertical-scoped status messages and never abort or interrupt an active Main stream
  or recording.

![Companion Canvas Settings dialog showing Canvas and Video resolution/mode controls, Linked Output Triggers, independent Companion Recording overrides, and independent Companion Streaming RTMP/RTMPS configuration](images/vertical-canvas-settings.png)

## Automatic Compatibility with Aitum Vertical

If you already use the third-party [`Aitum/obs-vertical-canvas`](https://github.com/Aitum/obs-vertical-canvas)
(`vertical-canvas`) or `aitum-stream-suite` plug-in, OBS-Studio-Rust automatically detects
it after module loading and **non-destructively defers** the built-in Companion Vertical
Canvas ([#7475](https://github.com/obs-rust/obs-studio/issues/7475)):

- No duplicate vertical GPU compositing, hardware encoder contention, or double linked
  recordings/streams.
- Your saved `[PortraitCanvas]` profile settings and companion scenes are preserved
  untouched, and the dock displays a clear status banner explaining which plug-in owns
  vertical output.
- Disabling or uninstalling the plug-in automatically restores the built-in Vertical Canvas
  on the next launch.
