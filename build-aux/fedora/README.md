# Fedora RPM Installer & Packager

Build, package, and install **OBS-Studio-Rust** natively on Fedora Linux as an `.rpm` package that installs **beside** Fedora's upstream `obs-studio` package without conflicts.

## Quick start

```sh
./build-aux/fedora/install-fedora.sh
```

This script:

1. Installs Fedora build dependencies via `dnf` (using `ffmpeg-free-devel` on stock Fedora, or keeping `ffmpeg-devel` when RPM Fusion is already enabled; `x264-devel` and `vlc-devel` are enabled automatically when available).
2. Configures CMake with the `fedora` preset (`CMAKE_INSTALL_PREFIX=/usr`, `CPACK_GENERATOR=RPM`, `OBS_BRAND_RUST=ON`, `lib64` via `GNUInstallDirs`).
3. Builds OBS-Studio-Rust with Ninja (downloading the pinned `soldr` toolchain automatically if needed).
4. Packages an `.rpm` using CPack (`cpack -G RPM`) with isolated private libraries under `/usr/lib64/obs-studio-rust`, runtime `Recommends` for `xdg-utils` and desktop portals, and `Suggests: v4l2loopback`.
5. Verifies package identity via `ci/app_identity_check.py rpm` (when `uv` is available) and installs the package via `sudo dnf install -y`.

## Common options

```sh
# Preview commands without changing anything
./build-aux/fedora/install-fedora.sh --dry-run

# Build the .rpm without installing it
./build-aux/fedora/install-fedora.sh --package-only

# Include the Chromium browser source plugin (fetches pinned CEF)
./build-aux/fedora/install-fedora.sh --with-browser

# Skip dnf dependency installation (when dependencies are already installed)
./build-aux/fedora/install-fedora.sh --no-deps

# Only install build dependencies
./build-aux/fedora/install-fedora.sh --deps-only

# Tag the RPM with a specific OBS-Studio-Rust version
./build-aux/fedora/install-fedora.sh --version 1.1.0 --package-only
```

## Manual CMake + CPack build

```sh
cmake --preset fedora -DOBS_RUST_VERSION=1.1.0
cmake --build build_fedora --parallel
cpack --config build_fedora/CPackConfig.cmake -G RPM -B build_fedora/rpm
sudo dnf install -y build_fedora/rpm/obs-studio-rust-*.rpm
```

## Side-by-side layout

- **GUI launcher:** `/usr/bin/obs-studio-rust-gui`
- **Desktop entry:** `/usr/share/applications/io.github.obs_rust.OBSStudioRust.desktop`
- **Private libraries & plugins:** `/usr/lib64/obs-studio-rust/` (excluded from global RPM `Provides`/`Requires` so it never conflicts with Fedora's `obs-studio-libs`)
- **Settings:** `~/.config/obs-studio-rust`

## Testing an installed Fedora RPM

Verify that the installed `obs-studio-rust` RPM maps its private `libobs.so` and restores a saved profile and scene collection containing screen capture (PipeWire), camera (PipeWire), and microphone (PulseAudio) in an isolated temporary config directory:

```sh
uv run --no-project build-aux/fedora/test-rpm.py
```
