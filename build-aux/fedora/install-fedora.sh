#!/bin/sh
# Build, package (.rpm), and install OBS-Studio-Rust on Fedora Linux.
#
#   ./build-aux/fedora/install-fedora.sh
#   ./build-aux/fedora/install-fedora.sh --package-only
#   ./build-aux/fedora/install-fedora.sh --with-browser
#   ./build-aux/fedora/install-fedora.sh --dry-run
#
# Options:
#   --deps-only                install Fedora build dependencies via dnf and exit
#   --no-deps                  skip installing build dependencies via dnf
#   --package-only             build and package the .rpm without installing it
#   --with-browser             fetch pinned CEF and enable the obs-browser plugin
#   --version <ver>            set OBS_RUST_VERSION (default: rust/libobs-rust crate version)
#   --build-dir <path>         override CMake build directory (default: build_fedora)
#   --out-dir <path>           override RPM output directory (default: <build-dir>/rpm)
#   --clean                    remove the build directory before configuring
#   --dry-run                  print the commands that would run; change nothing
#   -h, --help                 show this help

set -eu

SCRIPT_DIR="$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)"
REPO_ROOT="$(CDPATH='' cd -- "$SCRIPT_DIR/../.." && pwd)"

say() { printf '%s\n' "$*"; }
warn() { printf 'obs-studio-rust fedora: warning: %s\n' "$*" >&2; }
die() { printf 'obs-studio-rust fedora: error: %s\n' "$*" >&2; exit 1; }

usage() {
    say "usage: $0 [options]"
    say ""
    say "Build, package (.rpm), and install OBS-Studio-Rust on Fedora."
    say ""
    say "Options:"
    say "  --deps-only          install Fedora build dependencies via dnf and exit"
    say "  --no-deps            skip installing build dependencies via dnf"
    say "  --package-only       build and package the .rpm without installing it"
    say "  --with-browser       fetch pinned CEF and enable the obs-browser plugin"
    say "  --version <ver>      set OBS_RUST_VERSION (default: crate version from rust/libobs-rust/Cargo.toml)"
    say "  --build-dir <path>   override CMake build directory (default: build_fedora)"
    say "  --out-dir <path>     override RPM output directory (default: <build-dir>/rpm)"
    say "  --clean              remove the build directory before configuring"
    say "  --dry-run            print resolved commands without executing them"
    say "  -h, --help           show this help"
}

deps_only=0
no_deps=0
package_only=0
with_browser=0
clean_build=0
dry_run=0
version=""
build_dir="$REPO_ROOT/build_fedora"
out_dir=""

while [ $# -gt 0 ]; do
    case "$1" in
        --deps-only) deps_only=1 ;;
        --no-deps) no_deps=1 ;;
        --package-only) package_only=1 ;;
        --with-browser) with_browser=1 ;;
        --clean) clean_build=1 ;;
        --dry-run) dry_run=1 ;;
        --version)
            [ $# -ge 2 ] || die "--version requires a value (e.g. 1.1.0)"
            version="$2"
            shift
            ;;
        --version=*) version="${1#--version=}" ;;
        --build-dir)
            [ $# -ge 2 ] || die "--build-dir requires a directory path"
            build_dir="$2"
            shift
            ;;
        --build-dir=*) build_dir="${1#--build-dir=}" ;;
        --out-dir)
            [ $# -ge 2 ] || die "--out-dir requires a directory path"
            out_dir="$2"
            shift
            ;;
        --out-dir=*) out_dir="${1#--out-dir=}" ;;
        -h|--help) usage; exit 0 ;;
        *) die "unknown option: $1 (try --help)" ;;
    esac
    shift
done

if [ -z "$out_dir" ]; then
    out_dir="$build_dir/rpm"
fi

if [ -z "$version" ]; then
    cargo_toml="$REPO_ROOT/rust/libobs-rust/Cargo.toml"
    [ -f "$cargo_toml" ] || die "cannot find $cargo_toml"
    version="$(awk -F'"' '/^version[[:space:]]*=[[:space:]]*"/ { print $2; exit }' "$cargo_toml")"
    [ -n "$version" ] || die "failed to read version from $cargo_toml"
fi

case "$version" in
    *[!0-9A-Za-z.-]*|"")
        die "invalid version '$version' (expected <MAJOR>.<MINOR>.<PATCH>[-<suffix>])"
        ;;
esac

if [ -f /etc/os-release ]; then
    # shellcheck disable=SC1091
    os_id="$(. /etc/os-release && printf '%s' "${ID:-}")"
    os_ver="$(. /etc/os-release && printf '%s' "${VERSION_ID:-}")"
else
    os_id=""
    os_ver=""
fi

if [ "$os_id" != "fedora" ]; then
    warn "expected Fedora Linux (detected ID='${os_id:-unknown}'); continuing anyway"
fi

run_cmd() {
    if [ "$dry_run" -eq 1 ]; then
        printf '[dry-run]'
        for arg in "$@"; do
            printf ' %s' "$arg"
        done
        printf '\n'
        return 0
    fi
    "$@"
}

run_root() {
    if [ "$(id -u)" -eq 0 ]; then
        run_cmd "$@"
    elif command -v sudo >/dev/null 2>&1; then
        run_cmd sudo "$@"
    else
        die "root or sudo is required to run: $*"
    fi
}

install_fedora_deps() {
    command -v dnf >/dev/null 2>&1 || die "dnf is required on Fedora"

    # Official Fedora repositories (no third-party repo required).
    core_deps="
        alsa-lib-devel
        asio-devel
        cmake
        extra-cmake-modules
        fdk-aac-free-devel
        fontconfig-devel
        freetype-devel
        gcc
        gcc-c++
        glib2-devel
        jansson-devel
        json-devel
        libX11-devel
        libXScrnSaver-devel
        libXcomposite-devel
        libXdamage-devel
        libXinerama-devel
        libcmocka-devel
        libcurl-devel
        libdatachannel-devel
        libdrm-devel
        libglvnd-devel
        libqrcodegencpp-devel
        librist-devel
        libuuid-devel
        libv4l-devel
        libva-devel
        libvpl-devel
        libxcb-devel
        libxkbcommon-devel
        luajit-devel
        mbedtls-devel
        mesa-libEGL-devel
        mesa-libGL-devel
        ninja-build
        nv-codec-headers
        pciutils-devel
        pipewire-devel
        pipewire-jack-audio-connection-kit-devel
        pkgconf-pkg-config
        pulseaudio-libs-devel
        python3-devel
        qt6-qtbase-devel
        qt6-qtbase-private-devel
        qt6-qtsvg-devel
        rnnoise-devel
        rpm-build
        simde-devel
        speexdsp-devel
        srt-devel
        swig
        systemd-devel
        uthash-devel
        wayland-devel
        websocketpp-devel
        zlib-ng-compat-devel
    "

    # Avoid conflicting with RPM Fusion's ffmpeg-devel when already installed.
    ffmpeg_pkg="ffmpeg-free-devel"
    if rpm -q ffmpeg-devel >/dev/null 2>&1; then
        ffmpeg_pkg="ffmpeg-devel"
    fi

    say "Installing Fedora build dependencies..."
    # shellcheck disable=SC2086
    run_root dnf install -y $core_deps "$ffmpeg_pkg"

    # x264-devel (from RPM Fusion Free) is required by plugins/obs-x264.
    if [ "$dry_run" -eq 1 ]; then
        run_root dnf install -y x264-devel
        run_root dnf install -y --skip-unavailable vlc-devel
    else
        if ! rpm -q x264-devel >/dev/null 2>&1; then
            if ! run_root dnf install -y x264-devel; then
                die "x264-devel is required by obs-x264; enable RPM Fusion Free first: sudo dnf install -y https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-\$(rpm -E %fedora).noarch.rpm"
            fi
        fi
        if ! rpm -q vlc-devel >/dev/null 2>&1; then
            run_root dnf install -y vlc-devel >/dev/null 2>&1 || warn "optional package 'vlc-devel' unavailable (enable RPM Fusion Free to include VLC source support)"
        fi
    fi
}

ensure_submodules() {
    if [ ! -d "$REPO_ROOT/.git" ] && [ ! -f "$REPO_ROOT/.git" ]; then
        return 0
    fi
    missing_submodules=""
    for sub in plugins/obs-browser plugins/obs-websocket; do
        if [ ! -f "$REPO_ROOT/$sub/CMakeLists.txt" ]; then
            missing_submodules="$missing_submodules $sub"
        fi
    done
    if [ -n "$missing_submodules" ]; then
        say "Initializing required git submodules:$missing_submodules..."
        # shellcheck disable=SC2086
        run_cmd git -C "$REPO_ROOT" submodule update --init $missing_submodules
    fi
}

if [ "$no_deps" -eq 0 ]; then
    install_fedora_deps
fi

if [ "$deps_only" -eq 1 ]; then
    say "Fedora build dependencies are ready."
    exit 0
fi

if [ "$dry_run" -eq 0 ]; then
    command -v cmake >/dev/null 2>&1 || die "cmake is not installed (run without --no-deps)"
    command -v ninja >/dev/null 2>&1 || die "ninja is not installed (run without --no-deps)"
    command -v rpmbuild >/dev/null 2>&1 || die "rpmbuild is not installed (install rpm-build)"
fi

if [ "$clean_build" -eq 1 ] && [ -d "$build_dir" ]; then
    say "Cleaning build directory: $build_dir"
    run_cmd rm -rf "$build_dir"
fi

ensure_submodules

browser_flag="OFF"
cef_arg=""
if [ "$with_browser" -eq 1 ]; then
    command -v uv >/dev/null 2>&1 || die "--with-browser requires uv to run build-aux/appimage/fetch_cef.py"
    say "Fetching pinned Chromium Embedded Framework (CEF)..."
    if [ "$dry_run" -eq 1 ]; then
        cef_dir="$REPO_ROOT/.deps/cef_binary_pinned_linux_x86_64"
        run_cmd uv run --no-project "$REPO_ROOT/build-aux/appimage/fetch_cef.py" "$REPO_ROOT/.deps"
    else
        cef_dir="$(uv run --no-project "$REPO_ROOT/build-aux/appimage/fetch_cef.py" "$REPO_ROOT/.deps")"
    fi
    browser_flag="ON"
    cef_arg="-DCEF_ROOT_DIR=$cef_dir"
fi

vlc_flag="OFF"
if rpm -q vlc-devel >/dev/null 2>&1; then
    vlc_flag="ON"
fi

say "Configuring OBS-Studio-Rust ($version) for Fedora..."
if [ -n "$cef_arg" ]; then
    run_cmd cmake -S "$REPO_ROOT" -B "$build_dir" --preset fedora \
        "-DOBS_RUST_VERSION=$version" \
        "-DENABLE_BROWSER=$browser_flag" \
        "$cef_arg" \
        "-DENABLE_VLC=$vlc_flag"
else
    run_cmd cmake -S "$REPO_ROOT" -B "$build_dir" --preset fedora \
        "-DOBS_RUST_VERSION=$version" \
        "-DENABLE_BROWSER=$browser_flag" \
        "-DENABLE_VLC=$vlc_flag"
fi

say "Building OBS-Studio-Rust..."
run_cmd cmake --build "$build_dir" --parallel

say "Packaging RPM into $out_dir..."
run_cmd mkdir -p "$out_dir"
run_cmd cpack --config "$build_dir/CPackConfig.cmake" -G RPM -B "$out_dir"

if [ "$dry_run" -eq 1 ]; then
    arch="$(uname -m)"
    rpm_ver="$(printf '%s' "$version" | tr '-' '~')"
    rpm_hint="$out_dir/obs-studio-rust-${rpm_ver}-1.fc${os_ver:-XX}.${arch}.rpm"
    if [ "$package_only" -eq 0 ]; then
        run_root dnf install -y "$rpm_hint"
    fi
    say "Dry-run complete."
    exit 0
fi

rpm_path=""
for candidate in "$out_dir"/obs-studio-rust-*.rpm; do
    if [ -f "$candidate" ]; then
        rpm_path="$candidate"
    fi
done
[ -n "$rpm_path" ] || die "cpack succeeded but no obs-studio-rust-*.rpm was found in $out_dir"

if command -v sha256sum >/dev/null 2>&1; then
    (cd "$(dirname -- "$rpm_path")" && sha256sum "$(basename -- "$rpm_path")" > "$(basename -- "$rpm_path").sha256")
fi

if command -v uv >/dev/null 2>&1 && [ -f "$REPO_ROOT/ci/app_identity_check.py" ]; then
    say "Verifying RPM app identity..."
    uv run --no-project "$REPO_ROOT/ci/app_identity_check.py" rpm "$rpm_path"
fi

say "Built RPM package: $rpm_path"

if [ "$package_only" -eq 1 ]; then
    say "To install later, run:"
    say "  sudo dnf install -y \"$rpm_path\""
    exit 0
fi

say "Installing $rpm_path via dnf..."
run_root dnf install -y "$rpm_path"

say ""
say "Installed OBS-Studio-Rust ($version) on Fedora."
say "Launch with: obs-studio-rust-gui"
say "Installs beside upstream OBS; settings live in ~/.config/obs-studio-rust"
