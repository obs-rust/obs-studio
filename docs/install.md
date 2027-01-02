# Installing OBS-Studio-Rust (Full Guide)

> **Quickest path:** Visit **[obs-rust.com/#download](https://obs-rust.com/#download)** to have your OS and CPU architecture detected automatically, with one-line terminal installers, direct downloads, and per-file SHA-256 checksums.

OBS-Studio-Rust ships **Stable** (`obs-studio-rust-v*`, recommended) and **Beta** (nightly builds from `master`) packages on [GitHub Releases](https://github.com/obs-rust/obs-studio/releases). Every release includes a `SHA256SUMS` file.

It installs and runs **beside** upstream OBS Studio with its own app identity and per-user settings folder. On first start it copies your upstream OBS profiles, scenes, and plug-in settings without modifying the originals; later upstream changes are not imported again.

---

## Script installers

Both scripts fetch `SHA256SUMS` first and verify SHA-256 before mounting, extracting, or installing.

### macOS & Linux ([`installer/install.sh`](../installer/install.sh))

```sh
# Stable (default)
curl -fsSL https://obs-rust.com/install.sh | sh

# Beta (newest build from master)
curl -fsSL https://obs-rust.com/install.sh | sh -s -- --beta

# Dry-run preview (downloads nothing, changes nothing)
curl -fsSL https://obs-rust.com/install.sh | sh -s -- --dry-run
```

Useful flags:
- `--version <ver>` — pin a release (e.g. `--version 1.0.0`)
- `--format <appimage|flatpak|deb|rpm>` — Linux package format (default: `appimage`)
- `OBS_RUST_FEDORA_VERSION` — override Fedora release version for `--format rpm` (default: auto-detected from `/etc/os-release`)
- `--dir <path>` or `OBS_RUST_INSTALL_DIR` — override Linux symlink dir (default `~/.local/bin`) or macOS Applications dir (default `/Applications`, falling back to `~/Applications`)
- `--no-desktop` — Linux AppImage: skip `.desktop` launcher & icon installation

### Windows PowerShell ([`installer/install.ps1`](../installer/install.ps1))

Requires 64-bit Windows 10 or newer:

```powershell
# Stable (default)
irm https://obs-rust.com/install.ps1 | iex

# Beta (newest build from master, includes .msi installer)
& ([scriptblock]::Create((irm https://obs-rust.com/install.ps1))) -Beta

# Dry-run preview
& ([scriptblock]::Create((irm https://obs-rust.com/install.ps1))) -DryRun
```

Environment overrides (work with bare `irm ... | iex`): `OBS_RUST_CHANNEL=beta`, `OBS_RUST_VERSION=1.0.0`, `OBS_RUST_PORTABLE=1`, `OBS_RUST_SILENT=1`, `OBS_RUST_INSTALL_DIR`, `OBS_RUST_DRY_RUN=1`.

---

## Windows: Virtual Camera

The `.msi` installer registers the Virtual Camera. If a different OBS Studio installation already registered its camera, the installer does not change it.

The portable `.zip` does not register the camera, and OBS then shows no **Start Virtual Camera** button. To register it:

1. Close OBS.
2. In the OBS folder, open `core\win-dshow\data`.
3. Right-click `virtualcam-install.bat` and select **Run as administrator**.
4. Start OBS.

Before you move or delete the folder, run `virtualcam-uninstall.bat` from the same folder as an administrator.

---

## Verifying downloads manually

Download the package and `SHA256SUMS` from [GitHub Releases](https://github.com/obs-rust/obs-studio/releases), then verify:

- **Windows (PowerShell):** `Get-FileHash <file>`
- **macOS:** `shasum -a 256 <file>`
- **Linux:** `sha256sum <file>`

---

## Linux: NixOS

The simplest way to run the AppImage on NixOS is `appimage-run`:

```nix
programs.appimage.enable = true;
```

Then run `appimage-run ./OBS-Studio-Rust-*.AppImage`. It gives the AppImage the paths a regular distribution has, and OBS renders on your GPU and finds NVENC.

Running the AppImage directly works through `nix-ld`. Your configuration needs `hardware.graphics.enable = true;`, `programs.nix-ld.enable = true;`, and Wayland among `nix-ld`'s libraries:

```nix
programs.nix-ld.libraries = with pkgs; [ wayland ];
```

Without Wayland there, the AppImage stops at start and says so. You do not need to add `/run/opengl-driver/lib` or keyboard layouts: the AppImage finds driver libraries (for NVENC) and `/etc/X11/xkb` itself.

---

## Linux: Plug-ins for the AppImage

The AppImage loads plug-ins from the same per-user folders as OBS Studio on Linux, so plug-ins already installed for your account are picked up as-is. To add one, unpack its Linux build into either folder:

- `~/.local/share/obs-studio/plugins/<plugin>/` — module at `<plugin>/<plugin>.so` and data under `<plugin>/data/` (current layout).
- `~/.config/obs-studio/plugins/<plugin>/` — module at `<plugin>/bin/64bit/<plugin>.so` and data under `<plugin>/data/` (older layout used by many plug-in downloads).

Restart OBS-Studio-Rust and check **Tools → Plugin Manager**.

Plug-ins installed system-wide by a distribution package (`/usr/lib/obs-plugins` or `/usr/lib/<arch>/obs-plugins`) are **not** loaded because they were built against your distribution's OBS and Qt libraries rather than the ones inside the AppImage. Use the plug-in's own Linux download instead. A plug-in with custom Qt windows must target a Qt 6 release no newer than the one bundled in the AppImage; the bundled Qt does not include Qt WebEngine. If a plug-in does not load, **Tools → Plugin Manager** shows the loader's failure reason when one is available. Running the AppImage from a terminal shows the complete log; include that reason when you [file an issue](https://github.com/obs-rust/obs-studio/issues/new/choose).

---

## Linux: Flatpak settings & migration

The Flatpak bundle installs as `io.github.obs_rust.OBSStudioRust` beside upstream (`com.obsproject.Studio`) and pulls the Freedesktop runtime from Flathub:

```sh
flatpak install --user ./OBS-Studio-Rust-*-linux-x86_64.flatpak
flatpak run io.github.obs_rust.OBSStudioRust
```

- **Settings:** `~/.var/app/io.github.obs_rust.OBSStudioRust/config/obs-studio`
- **Plug-ins:** `~/.var/app/io.github.obs_rust.OBSStudioRust/data/obs-studio/plugins/`
- **Migrating scenes from upstream Flatpak:** copy `~/.var/app/com.obsproject.Studio/config/obs-studio` into `~/.var/app/io.github.obs_rust.OBSStudioRust/config/obs-studio`.

---

## Linux: Fedora (`.rpm`)

OBS-Studio-Rust supports native Fedora `.rpm` packaging that installs side-by-side with Fedora's upstream `obs-studio` package (private libraries in `/usr/lib64/obs-studio-rust/`, GUI binary `/usr/bin/obs-studio-rust-gui`).

### Build and install natively from source on Fedora

```sh
./build-aux/fedora/install-fedora.sh
```

The helper script installs Fedora build dependencies via `dnf`, builds with the `fedora` CMake preset, creates a verified `.rpm` via `cpack -G RPM`, and installs it with `sudo dnf install -y`. Pass `--package-only` to build the `.rpm` without installing, `--with-browser` to include the Chromium browser source, or `--dry-run` to preview every command. See [`build-aux/fedora/README.md`](../build-aux/fedora/README.md) for all options.

### Install a published `.rpm` via `install.sh`

```sh
curl -fsSL https://obs-rust.com/install.sh | sh -s -- --format rpm
```

Or install a local `.rpm` file directly:

```sh
sudo dnf install -y ./obs-studio-rust-*.rpm
```

For the virtual camera, see [Linux: Virtual Camera](#linux-virtual-camera).

---

## Linux: Virtual Camera

The virtual camera needs the `v4l2loopback` kernel module. No package of OBS-Studio-Rust contains it, because it must match the kernel of your computer. Without it, **Start Virtual Camera** shows what is missing instead of starting the camera.

Install the module on the computer itself, also if you use the AppImage or the Flatpak:

| Distribution | Command |
|---|---|
| Ubuntu, Linux Mint | `sudo apt install v4l2loopback-dkms` |
| Debian | `sudo apt install v4l2loopback-dkms linux-headers-amd64` |
| Fedora | `sudo dnf install akmod-v4l2loopback` |
| Arch Linux | `sudo pacman -S v4l2loopback-dkms linux-headers` |

- **Fedora:** the package is in [RPM Fusion](https://rpmfusion.org/Configuration) (free), so enable that repository first. The module is built for your kernel after the installation, which takes some minutes.
- **Other kernels:** the module is compiled on your computer and needs the headers of the kernel you run. On Arch Linux, replace `linux-headers` with the package of your kernel, for example `linux-lts-headers` or `linux-zen-headers`.

Then restart OBS. You do not have to load the module: when you start the virtual camera, OBS asks for your password and loads it.

To check that the module is installed, run `modinfo v4l2loopback`.

### Secure Boot

With Secure Boot on, the kernel refuses a module that is not signed with a key that your computer trusts. The module is then installed, but it does not load (`Key was rejected by service`). `mokutil --sb-state` shows if Secure Boot is on.

- **Ubuntu, Linux Mint:** if the installation asks for a password, choose one and restart. Select **Enroll MOK** on the blue screen and type the same password.
- **Debian:** enroll the key that signs the module, as described in the [Debian wiki](https://wiki.debian.org/SecureBoot).
- **Fedora:** make and enroll the key once, as described in [RPM Fusion: Secure Boot](https://rpmfusion.org/Howto/Secure%20Boot).
- **Arch Linux:** sign the module with your own key, as described in the [Arch wiki](https://wiki.archlinux.org/title/Unified_Extensible_Firmware_Interface/Secure_Boot).

---

## Settings directories by platform

| Platform / Package | Settings directory |
|---|---|
| Windows (`.msi` / `.zip`) | `%APPDATA%\obs-studio-rust` |
| macOS (`.dmg`) | `~/Library/Application Support/obs-studio-rust` |
| Linux (AppImage / `.deb` / `.rpm`) | `~/.config/obs-studio-rust` |
| Linux (Flatpak) | `~/.var/app/io.github.obs_rust.OBSStudioRust/config/obs-studio` |
