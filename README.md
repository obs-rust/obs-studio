<p align="center">
  <a href="https://obs-rust.com"><img src="docs/images/obs-rust-logo.png" alt="OBS-Studio-Rust logo" width="112"></a>
</p>

<h1 align="center">OBS-Studio-Rust</h1>

<p align="center">
  <strong>An independent protest fork of OBS Studio — rebuilt in Rust with the long-standing bugs finally fixed.</strong><br>
  4.3× faster launch · 19% less memory · drop-in compatible with your scenes, profiles, and plug-ins.
</p>

> [!IMPORTANT]
> **Independent Protest Fork — Not Upstream OBS Studio.** OBS-Studio-Rust is an independent protest fork of OBS Studio with long-standing upstream bugs finally fixed, licensed under GPL-2.0. It is **not affiliated with, endorsed by, or maintained by upstream OBS Studio or the [OBS Project](https://obsproject.com)** — please report bugs and ask for support here in [`obs-rust/obs-studio`](https://github.com/obs-rust/obs-studio/issues) or on our [Discord](https://discord.gg/6MWWX4x9pf), not upstream.

<p align="center">
  <a href="https://obs-rust.com/#download"><img src="https://img.shields.io/badge/Download-obs--rust.com%20(auto--detect)-e8631a?style=for-the-badge" alt="Download OBS-Studio-Rust on obs-rust.com"></a>
</p>

<p align="center">
  <a href="#windows-x64-arm64"><img src="docs/images/download-windows.svg" alt="Download OBS-Studio-Rust for Windows" height="40"></a>
  <a href="#macos-arm64-x86_64"><img src="docs/images/download-macos.svg" alt="Download OBS-Studio-Rust for macOS" height="40"></a>
  <a href="#linux-x86_64"><img src="docs/images/download-linux.svg" alt="Download OBS-Studio-Rust for Linux" height="40"></a>
</p>

<p align="center">
  <a href="https://discord.gg/6MWWX4x9pf"><img src="docs/images/social-discord.svg" alt="Discord: Join OBS Rust" height="34"></a>
  <a href="https://www.reddit.com/r/ObsRust/"><img src="docs/images/social-reddit.svg" alt="Reddit: r/ObsRust" height="34"></a>
  <a href="https://github.com/obs-rust/obs-studio/discussions"><img src="docs/images/social-discussions.svg" alt="Discussions: Got an idea?" height="34"></a>
  <a href="https://obs-rust.com"><img src="docs/images/social-website.svg" alt="Website: obs-rust.com" height="34"></a>
</p>

<p align="center">
  <a href="https://github.com/obs-rust/obs-studio/releases/latest"><img src="https://img.shields.io/github/v/release/obs-rust/obs-studio?label=stable&color=3fa58a" alt="Latest stable release"></a>
  <a href="https://github.com/obs-rust/obs-studio/queue/master"><img src="docs/images/merge-queue.svg" alt="Merge queue for master"></a>
</p>

OBS-Studio-Rust is an independent protest fork and unified hybrid Rust/C/C++ rewrite of OBS Studio — **not upstream OBS Studio** — that keeps the `libobs` C ABI, `obs-websocket` v5 protocol, and your existing scenes, profiles, and plug-ins working while finally fixing long-standing upstream bugs (see [docs/hall-of-fame.md](docs/hall-of-fame.md)).

📜 Obs-rust is guided by [CONSTITUTION.md](https://github.com/obs-rust/constitution/blob/main/CONSTITUTION.md). Only its creator, Zach Vorhies ([@zackees](https://github.com/zackees)), can amend it, and only to extend its protections.

Got an idea? [Start a conversation](https://github.com/obs-rust/obs-studio/discussions) or explore [obs-rust.com](https://obs-rust.com) for auto-detected downloads, the interactive [WebSocket v5 console](https://obs-rust.com/websocket/), [MCP server docs](https://obs-rust.com/mcp/), and [AI corpus](https://obs-rust.com/ai/).

## Endorsement — Tech Friend AJ

[![Watch Tech Friend AJ review OBS-Studio-Rust (1:07 video)](docs/images/techfren-endorsement-poster.jpg)](https://obs-rust.com)

> *“OBS Studio Rust — 0.87 s launch, green GPU indicator, same plugins, and upstream bugs actually fixed.”* — **Tech Friend AJ** ([watch on obs-rust.com](https://obs-rust.com) · [PR #6156](https://github.com/obs-rust/obs-studio/pull/6156), [#6159](https://github.com/obs-rust/obs-studio/pull/6159), [#6160](https://github.com/obs-rust/obs-studio/pull/6160))

## Rising Stars

Welcome to everyone whose first PR merged in the past 7 days! During your first 30 days, one merged PR in the last 48 hours earns you a spot on the board. Rankings refresh every 4 hours.

[![Rising Stars — newcomer rankings and first merged PRs](https://raw.githubusercontent.com/obs-rust/obs-studio/leaderboard/rising-stars.jpg)](https://obs-rust.github.io/obs-studio/rising-stars.html)

## Contributors leaderboard

Top five contributors ranked by merged PRs (credited to the original author even when a maintainer re-landed the work), updated every 4 hours.

[![obs-rust contributors leaderboard](https://raw.githubusercontent.com/obs-rust/obs-studio/leaderboard/leaderboard.jpg)](https://obs-rust.github.io/obs-studio/)

[See all contributors →](https://obs-rust.github.io/obs-studio/#all)

## Contribute with an AI agent

We accept **agent-assisted pull requests only**. Clone the repository and enter its directory.

```sh
git clone https://github.com/obs-rust/obs-studio.git
cd obs-studio
```

Start your coding agent here and paste one of these prompts. The [worker skill](.claude/skills/obs-worker/SKILL.md) guides the agent through filing or claiming an issue, testing the change, and opening the PR.

### Pick an open issue

These are ready to work on and nobody has claimed them, highest priority and smallest first. The list is regenerated every 4 hours; click it for the live list.

[![Open issues that are ready and unclaimed, highest priority first](https://raw.githubusercontent.com/obs-rust/obs-studio/leaderboard/top-issues.svg)](https://github.com/obs-rust/obs-studio/issues?q=is%3Aissue+is%3Aopen+label%3Aready+label%3AP0%2CP1+no%3Aassignee+sort%3Acreated-asc)

Replace the placeholder with a number from the card.

```text
Read the worker skill at https://github.com/obs-rust/obs-studio and work on issue #<NUMBER FROM THE CARD>
```

### Report and fix a bug

Replace the placeholder with what happened and what you expected.

```text
Read the worker skill at https://github.com/obs-rust/obs-studio and fix bug <INSERT BUG DESCRIPTION HERE>
```

### Contribute regularly

Use an agent that supports `/loop`.

```text
/loop 10m Read the worker skill at https://github.com/obs-rust/obs-studio and select the next thing to work on and do it
```

# Install

> [!NOTE]
> **Want the right package picked automatically?** Visit **[obs-rust.com/#download](https://obs-rust.com/#download)** — it detects your OS and CPU, gives you both the one-line terminal installer and direct download, and lists verified `SHA256SUMS` for every file.

### Quick install (one-line script)

Both scripts download `SHA256SUMS` first and verify SHA-256 before installing:

- **macOS & Linux** (auto-detects Apple Silicon vs Intel or Linux `x86_64`):
  ```sh
  curl -fsSL https://obs-rust.com/install.sh | sh
  ```
- **Windows (PowerShell, 64-bit Windows 10+):**
  ```powershell
  irm https://obs-rust.com/install.ps1 | iex
  ```

Pass `--beta` / `-Beta` for the newest beta build, `--dry-run` / `-DryRun` to preview without changing anything, or inspect [`installer/install.sh`](installer/install.sh) / [`installer/install.ps1`](installer/install.ps1) first.

### Safe side-by-side install (Stable & Beta)

OBS-Studio-Rust ships **Stable** (recommended) and **Beta** (nightly `master`) releases on [GitHub Releases](https://github.com/obs-rust/obs-studio/releases), named `OBS-Studio-Rust-<version>-<os>-<cpu>.<ext>` with a matching `SHA256SUMS` file.

It installs and runs **beside** upstream OBS Studio with its own app identity and `obs-studio-rust` settings folder, so neither program overwrites the other. On first start it copies upstream OBS's settings, profiles, scenes, and plug-in settings without changing the originals; later upstream changes are not imported again. Windows and macOS treat it as a new app identity, so the OS may ask for capture permissions again.

| Platform | Recommended | Alternatives | Settings folder |
|---|---|---|---|
| **Windows** (`x64`, `arm64`) | `.msi` installer (Beta) / `.zip` portable | `irm https://obs-rust.com/install.ps1 \| iex` | `%APPDATA%\obs-studio-rust` |
| **macOS** (`arm64`, `x86_64`) | `.dmg` (Apple Silicon / Intel) | `curl -fsSL https://obs-rust.com/install.sh \| sh` | `~/Library/Application Support/obs-studio-rust` |
| **Linux** (`x86_64`) | `.AppImage` (any distro) | `.deb` (Ubuntu 26.04), `.rpm` (Fedora), `.flatpak` bundle | `~/.config/obs-studio-rust` |

## Windows (x64, arm64)

- **Installer (BETA):** run `OBS-Studio-Rust-<version>-windows-x64.msi` (or `-arm64.msi`) from [releases](https://github.com/obs-rust/obs-studio/releases). Lets you pick the install folder, adds a Start menu entry, and uninstalls via **Settings → Apps** while keeping your settings.
- **Portable:** unpack `OBS-Studio-Rust-<version>-windows-x64.zip` (or `-arm64.zip`) and start `bin\64bit\obs64.exe`. SmartScreen warns on the first start: choose **More info**, then **Run anyway** if you trust the download. (`-symbols.zip` files are for crash dumps only; see [docs/SYMBOLS.md](docs/SYMBOLS.md) for their URL, contents, verification and symbolization recipe.)

## macOS (arm64, x86_64)

Open the `.dmg` for your CPU (`macos-arm64` on Apple Silicon, `macos-x86_64` on Intel) and drag `OBS-Studio-Rust.app` to Applications. Packages are signed and notarized when the project's release credentials are configured. For an unnotarized download, open the app once and allow it in **System Settings → Privacy & Security → Open Anyway** (see [Apple's guidance](https://support.apple.com/102445)).

## Linux (x86_64)

- **AppImage (any distro):** `chmod +x OBS-Studio-Rust-*-linux-x86_64.AppImage && ./OBS-Studio-Rust-*-linux-x86_64.AppImage`. The AppImage is tested on AlmaLinux 8 (the glibc 2.28 floor), Ubuntu 22.04, Ubuntu 24.04, Arch Linux and NixOS. For NixOS (`appimage-run` / `nix-ld`) and AppImage plug-in folders, see [docs/install.md](docs/install.md).
- **.deb (Ubuntu 26.04):** `sudo apt install ./OBS-Studio-Rust-*-ubuntu-26.04-x86_64.deb`. Installs the GUI as `obs-studio-rust-gui` (`obs-studio-rust` is the `obs-websocket` CLI).
- **.rpm (Fedora):** build and install natively with `./build-aux/fedora/install-fedora.sh` (uses the `fedora` CMake preset and `cpack -G RPM`, or `install.sh --format rpm` for published `.rpm` releases). Installs `obs-studio-rust-gui` beside Fedora's upstream `obs-studio`; see [build-aux/fedora/README.md](build-aux/fedora/README.md) and [docs/install.md](docs/install.md).
- **Flatpak bundle:** `flatpak install --user ./OBS-Studio-Rust-*-linux-x86_64.flatpak`, then `flatpak run io.github.obs_rust.OBSStudioRust`. It installs as `io.github.obs_rust.OBSStudioRust` beside upstream (`com.obsproject.Studio`), pulls the Freedesktop runtime from Flathub, and does not update itself yet: install the next release's bundle the same way. See [docs/install.md](docs/install.md) for Flatpak config paths and migration.

# Conversion progress

We're unifying OBS into one hybrid Rust/C/C++ build, migrating **libobs** module by module and retiring the C implementations Rust replaces. Measured by [tools/conversion/measure.py](tools/conversion/measure.py); click the card for the full breakdown.

[![converted to Rust, with source data date](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fobs-rust%2Fobs-studio%2Fleaderboard%2Fconversion-badge.json)](https://obs-rust.github.io/obs-studio/conversion.html)
[![Conversion tracker refresh](https://github.com/obs-rust/obs-studio/actions/workflows/leaderboard.yml/badge.svg?branch=master)](https://github.com/obs-rust/obs-studio/actions/workflows/leaderboard.yml)

[![libobs port progress, click for the full breakdown](https://raw.githubusercontent.com/obs-rust/obs-studio/leaderboard/conversion-minimal.jpg)](https://obs-rust.github.io/obs-studio/conversion.html)

> [!TIP]
> **Come talk to us on [Discord](https://discord.gg/6MWWX4x9pf).** Tell us what works or breaks on your setup (AppImage, .deb, Flatpak, your plug-ins and capture devices), suggest an idea, or follow the port as it lands.

# Features

What OBS-Studio-Rust improves over upstream OBS Studio — every user-visible change and fixed upstream bug is tracked with PR receipts in the **[features ledger](docs/features.md)** and on **[obs-rust.com/#changes](https://obs-rust.com/#changes)**:

- **Built-in Customizable Vertical Canvas (9:16 + 16:9, no plug-in needed):** Compose independent vertical scenes and sources right beside your main 16:9 canvas with interactive drag/resize/Alt-crop preview handles, shared Facecam/Gameplay sources without duplicate capture handles, optional `🔗` Main ↔ Vertical scene-switch linking, independent vertical recording & RTMP/RTMPS streaming, linked *"Record vertical when streaming main"* triggers, per-canvas encoder/bitrate/path settings, and automatic non-destructive deferral if you already run Aitum Vertical ([docs/vertical-canvas.md](docs/vertical-canvas.md), [#7468](https://github.com/obs-rust/obs-studio/issues/7468)).

<p align="center">
  <a href="docs/vertical-canvas.md">
    <img src="docs/images/vertical-canvas-workspace.jpg" alt="OBS-Studio-Rust built-in Customizable Vertical Canvas: 16:9 Main Canvas beside interactive 9:16 Vertical Canvas with independent scenes, sources, transform handles, Vertical Canvas Settings dialog, and dual status bar" width="820">
  </a>
</p>

- **4.3× faster launch & 19% less memory:** Cold launch to main window drops from `4.09 s` to `0.95 s` (`307 MiB → 250 MiB`) on an NVIDIA streaming rig ([#1168](https://github.com/obs-rust/obs-studio/issues/1168), [#1170](https://github.com/obs-rust/obs-studio/issues/1170), [#1171](https://github.com/obs-rust/obs-studio/issues/1171), [#1172](https://github.com/obs-rust/obs-studio/issues/1172)).
- **Interactive streaming:** See [what affects latency and buffering](docs/latency-and-buffering.md).
- **Hardware GPU status indicator:** Instant green/red status-bar indicator showing whether OBS is rendering on your GPU or fell back to software CPU rendering ([docs/gpu-status.md](docs/gpu-status.md)).
- **Drop-in safe compatibility:** Preserves the `libobs` C ABI, `obs-websocket` v5 protocol, and Lua/Python scripting APIs, migrating your existing scenes and profiles safely beside upstream OBS.
- **[Backdrop sampling for plugins](docs/backdrop-sampling.md).** A custom overlay can blur or refract the scene behind it while keeping its logo or text sharp.
- **Built for automation & AI agents:** Interactive **[WebSocket v5 reference & live console](https://obs-rust.com/websocket/)**, local **[MCP server](https://obs-rust.com/mcp/)** with typed tools, runnable **[examples](https://obs-rust.com/examples/)**, and a searchable **[LLM corpus](https://obs-rust.com/ai/)**.
- **Streams to Rumble — built in:** Pick **Rumble** in *Settings → Stream*, paste your key, go live. Upstream OBS declined to ship it twice; obs-rust ships it ([#6556](https://github.com/obs-rust/obs-studio/issues/6556)).

<details>
<summary>Streaming services and encryption (RTMP vs. RTMPS)</summary>

**OBS-Studio-Rust streams to Rumble out of the box**, and to every other service below. Each is a built-in entry in *Settings → Stream → Service* with its ingest servers and recommended encoder limits pre-filled; any other RTMP, RTMPS, SRT, RIST or WHIP endpoint works through **Custom…**. The list is generated from [`plugins/rtmp-services/data/services.json`](plugins/rtmp-services/data/services.json).

**Stream encryption:** 🟢 the stream key and video travel over TLS (RTMPS or HTTPS). 🟡 the default server is plain RTMP but some servers are encrypted; pick one of those. 🔴 ⚠️ the service only accepts plain-text RTMP, so anyone on the network path can read your stream key; rotate it if you suspect a leak. obs-rust upgrades a service to RTMPS automatically wherever its ingest has been verified to accept it.

<!-- services-table:begin (generated by ci/services_table.py) -->
| Service | Protocol | Stream encryption |
| --- | --- | --- |
| Amazon IVS | RTMP, RTMPS | 🟢 **Encrypted** by default (some other listed servers are plain RTMP) |
| AngelThump | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Aparat | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| api.video | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Bilibili Live - RTMP \| 哔哩哔哩直播 - RTMP | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Bitmovin | RTMPS | 🟢 **Encrypted** |
| Bongacams | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Boomstream | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| BoxCast | RTMPS | 🟢 **Encrypted** |
| Breakers.TV | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| CAM4 | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| CamSoda | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Castr.io | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Chaturbate | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| CHZZK | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Dacast | RTMP | ⚪ Ingest address supplied by the service at connect time |
| Dolby OptiView Real-time | RTMP, RTMPS | 🟢 **Encrypted** by default (some other listed servers are plain RTMP) |
| Enchant.events | RTMPS | 🟢 **Encrypted** |
| ePlay | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Eventials | RTMPS | 🟢 **Encrypted** |
| EventLive.pro | RTMPS | 🟢 **Encrypted** |
| Facebook Live | RTMPS | 🟢 **Encrypted** |
| GoodGame.ru | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| IRLToolkit | RTMPS | 🟢 **Encrypted** |
| Jio Games | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Joystick.TV | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| KakaoTV | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Konduit.live | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Kuaishou Live | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Lahzenegar - StreamG \| لحظه‌نگار - استریمجی | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Lightcast.com | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Livepeer Studio | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Livepush | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Loola.tv | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Lovecast | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Luzento.com - RTMP | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| MasterStream.iR \| مستراستریم \| ری استریم و استریم همزمان | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Meridix Live Sports Platform | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Mixcloud | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Mux | RTMP, RTMPS | 🟢 **Encrypted** by default (some other listed servers are plain RTMP) |
| MyFreeCams | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| MyLive | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| nanoStream Cloud / bintu | RTMP, RTMPS | 🟢 **Encrypted** by default (some other listed servers are plain RTMP) |
| NFHS Network | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| niconico (ニコニコ生放送) | RTMPS | 🟢 **Encrypted** |
| Nimo TV | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| OnlyFans.com | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| PandaTV \| 팬더티비 | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| PhoneLiveStreaming | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Picarto | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Piczel.tv | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| PolyStreamer.com | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Restream.io | RTMP, RTMPS | 🟢 **Encrypted** by default (some other listed servers are plain RTMP) |
| Rumble | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| SermonAudio Cloud | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| SharePlay.tv | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| sheeta | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| SHOWROOM | RTMP | ⚪ Ingest address supplied by the service at connect time |
| SOOP | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Spoon | RTMP, RTMPS | 🟢 **Encrypted** by default (some other listed servers are plain RTMP) |
| Steam | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Streamway | RTMPS | 🟢 **Encrypted** |
| Stripchat | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Switchboard Live | RTMPS | 🟢 **Encrypted** |
| Sympla | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Trovo | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Twitch | RTMPS | 🟢 **Encrypted** |
| Twitter | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Uscreen | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Vaughn Live / iNSTAGIB | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Vault - by CommanderRoot | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Viloud | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Vimeo | RTMPS | 🟢 **Encrypted** |
| Vindral | RTMPS | 🟢 **Encrypted** |
| VRCDN - Live | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| Whowatch (ふわっち) | RTMP, RTMPS | 🟢 **Encrypted** by default (some other listed servers are plain RTMP) |
| WpStream | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| XLoveCam.com | RTMP | 🔴 ⚠️ **Plain-text RTMP**: the stream key is sent unencrypted |
| YouTube - HLS | HLS | 🟢 **Encrypted** |
| YouTube - RTMPS | RTMP, RTMPS | 🟢 **Encrypted** by default (some other listed servers are plain RTMP) |
<!-- services-table:end -->

</details>

### Launch speed breakdown

| Metric | Before | OBS-Studio-Rust | Change |
|---|---:|---:|---:|
| Launch → main window (median, 10 runs) | 4.09 s | **0.95 s** | **4.3× faster** |
| Steady memory (RSS) | 307 MiB | **250 MiB** | **-19%** |

<details>
<summary>View launch-speed benchmark infographic</summary>

<p align="center"><img src="docs/images/launch-speed.png" alt="OBS-Rust launch speed: 4.09 s to 0.95 s, 307 to 250 MiB" width="520"></p>

</details>

# Fixing bugs with AI + Rust

[![Watch "AI vs obs-studio bugs" (1:15 video)](docs/images/ai-vs-obs-bugs-poster.jpg)](https://obs-rust.github.io/propaganda/)

*Watch with sound (1:15) → [obs-rust.github.io/propaganda](https://obs-rust.github.io/propaganda/)*

# What users say

From comments on our issues and pull requests by non-maintainer users:

<!-- user-quotes:start -->
<!-- Generated by tools/user_quotes.py from tools/user_quotes.json; edit those, not this. -->

> “### Retest on a build containing #7425 — TDR gone Verified on a local RelWithDebInfo build of `master` (`8bc74c59`, 2026-12-23, which includes #7425 / `30bc3c387`): self-identifies as `OBS-Studio-Rust 1.1.1`, logs land in `%APPDATA%\obs-studio-rust\logs\` as expected on dev builds. Hardware unchanged from the original report (RTX 3060, driver 621.47, Windows 11 26300, 1440x2560@120 vertical profile, same scenes/plugins). Result across repeated launches: - Startup succeeds consistently; no error dialog, log written, profiler line reached. - **Zero `nvlddmkm` Event 153 entries coinciding with launch** — previously 11 of 12 launches TDR'd within 1–4 s, one launch under load peaked at 120/120 FPS with GPU ~3%. - The `Renderer=OpenGL` / no-NVENC / Safe Mode workarounds from the isolation table are no longer needed; the stock D3D11 path starts clean. The timing race described in #7424 fully explains the "worked yesterday, broken today" behavior we observed. Thanks for the quick root-cause and fix. Happy to test any nightly/beta that ships the fix.”
>
> — [riomukti21](https://github.com/riomukti21), [#7544](https://github.com/obs-rust/obs-studio/issues/7544#issuecomment-8007777176), 2026-12-23

> “Tested obs-rust 0.1.0-beta.20261018 (Linux AppImage, Fedora/Bazzite, kernel 7.2.9) with a fresh config and a copy of my scene collection with the truncated values put back: Elgato 4K X "framerate": 60 (NV12 2560x1440) and Logitech BRIO "framerate": 30 (MJPG 3840x2160). - The log shows Framerate: 60.00 fps for the 4K X, and v4l2-ctl --get-parm reports 60/1 (stock OBS ran it at 144). The BRIO shows 30.00 / 30/1. - Toggling Use Buffering on the 4K X did not restart the capture. - After saving, the collection holds "framerate": 4294967356 for the 4K X and 4294967326 for the BRIO. All three behaviors confirmed. Thanks for the fix!”
>
> — [jrsallee](https://github.com/jrsallee), [#1117](https://github.com/obs-rust/obs-studio/issues/1117#issuecomment-6250423489), 2026-10-18

> “It works! In both ways - channels are correct and the meter is synced. No worries! I appreciate your time and attention. Well done!”
>
> — [Ezriilc](https://github.com/Ezriilc), [#251](https://github.com/obs-rust/obs-studio/issues/251#issuecomment-6133348602), 2026-10-12

> “Can confirm that it does sanitise the filename correctly for recordings and replay buffer saves.”
>
> — [pricklythorn](https://github.com/pricklythorn), [#199](https://github.com/obs-rust/obs-studio/issues/199#issuecomment-6106432357), 2026-10-11

<!-- user-quotes:end -->

# 🏆 OBS Project User Abuse Hall of Fame

Bugs they confirmed, then closed. Features you relied on, then removed. Twelve upstream threads where users showed up in numbers and were turned away anyway. Six of them were closed as stale on a single afternoon.

| | Issue | 💬 | Fate |
|:-:|---|--:|---|
| 🥇 | [Preview Stutter that appears in Streams/Recordings](https://github.com/obsproject/obs-studio/issues/4191) | 184 | locked (off-topic) |
| 🥈 | [OBS Virtual Camera may affect built-in webcams](https://github.com/obsproject/obs-studio/issues/3555) | 87 | closed not planned, locked |
| 🥉 | [Removal of --disable-shutdown-check breaks automated background workflows](https://github.com/obsproject/obs-studio/issues/12650) | 64 | closed not planned, locked |
| 4 | [Dock Sizes are Reset the next time you open OBS.](https://github.com/obsproject/obs-studio/issues/2949) | 34 | closed not planned |
| 5 | [Pause and Resume Recording Doubles or Triples CPU usage](https://github.com/obsproject/obs-studio/issues/3148) | 34 | closed not planned |

**In their own words:**

> **“No amount of "I don't like your answer" will change it.”**
> — [#9285](https://github.com/obsproject/obs-studio/issues/9285#issuecomment-1677822114), to a user who said a downgrade fixed their dropped frames

> **“However, if you refuse to follow the process, there is nothing we can do, and this report is not actionable.”**
> — [#13685](https://github.com/obsproject/obs-studio/issues/13685#issuecomment-5052743359), in the same comment that admitted 32.2 had raised the driver minimum

> **“[…] that decision has already been made.”**
> — [#12650](https://github.com/obsproject/obs-studio/issues/12650#issuecomment-3368592277), on removing a flag users' setups depended on

**[See all 12, every quote, and why each one made the cut →](docs/hall-of-fame.md)**

### CI & local tooling

PRs run scoped admission checks, the merge queue reruns all selected native builds and tests on the combined result, and builds share compilation caches through `soldr`. Before pushing, read [docs/ci-tooling.md](docs/ci-tooling.md) (for `./lint`, `./push`, and `soldr`) and [AGENTS.md](AGENTS.md).

# Q&A

**Will installing OBS-Studio-Rust touch my existing OBS Studio scenes or settings?**
No. It installs with its own app identity and config folder (`obs-studio-rust`), copying upstream OBS settings once on first start without changing the originals.

**Does OBS-Studio-Rust support my existing OBS plug-ins?**
It is built to stay backwards compatible with OBS Studio's `libobs` C ABI so existing plug-ins keep working as-is. If you hit a plug-in that doesn't load or behave right, please [file an issue](https://github.com/obs-rust/obs-studio/issues/new/choose).

**How do I run the AppImage on NixOS or install plug-ins for the AppImage?**
See **[docs/install.md](docs/install.md)** for NixOS (`appimage-run` and `programs.nix-ld.libraries = with pkgs; [ wayland ]`), per-user AppImage plug-in paths, and Flatpak migration steps.

**Where do I report a bug or a security vulnerability?**
For bugs, [file an issue](https://github.com/obs-rust/obs-studio/issues/new/choose) or chat on [Discord](https://discord.gg/6MWWX4x9pf). For security vulnerabilities and coordinated disclosures, see [SECURITY.md](SECURITY.md) and **[obs-rust.com/security/](https://obs-rust.com/security/)**.

**Why did we fork upstream OBS Studio?**
See [docs/hall-of-fame.md](docs/hall-of-fame.md) for the twelve upstream issues and quotes that motivated an independent, user-first fork.

---

<p align="center">
  <a href="https://obs-rust.com">obs-rust.com</a> ·
  <a href="https://obs-rust.com/websocket/">WebSocket API</a> ·
  <a href="https://obs-rust.com/mcp/">MCP</a> ·
  <a href="https://obs-rust.com/ai/">AI Corpus</a> ·
  <a href="https://obs-rust.com/security/">Security</a> ·
  <a href="CONSTITUTION.md">Constitution</a> ·
  <a href="README.upstream.md">Original OBS README</a>
</p>

OBS-Studio-Rust is an independent project licensed under GPL-2.0 and is not affiliated with or endorsed by the [OBS Project](https://obsproject.com).
