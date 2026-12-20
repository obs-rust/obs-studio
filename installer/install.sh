#!/bin/sh
# Install OBS-Studio-Rust on macOS or Linux.
#
#   curl -fsSL https://obs-rust.com/install.sh | sh
#   curl -fsSL https://obs-rust.com/install.sh | sh -s -- --beta
#   curl -fsSL https://obs-rust.com/install.sh | sh -s -- --dry-run
#
# Flags:
#   --beta                     install the newest obs-studio-rust-v* beta prerelease
#   --version <ver>            install a specific version/tag (e.g. 1.0.0 or obs-studio-rust-v1.0.0)
#   --format <appimage|flatpak|deb|rpm>  Linux package format (default: appimage)
#   --dir <path>               override install directory
#   --no-desktop               Linux AppImage only: skip .desktop entry and icon installation
#   --allow-unsigned           macOS only: allow installing an unsigned bundle (e.g. local fork build)
#   --dry-run                  print resolved release, URLs, and destination; change nothing
#   -h, --help                 show this help
#
# Environment:
#   OBS_RUST_CHANNEL           "stable" (default) or "beta"
#   OBS_RUST_VERSION           pin a specific version/tag
#   OBS_RUST_INSTALL_DIR       override install directory (Linux bin symlink dir or macOS app dir)
#   OBS_RUST_FEDORA_VERSION    pin Fedora release version for --format rpm (default: /etc/os-release)
#   OBS_RUST_DRY_RUN=1         same as --dry-run
#
# Every download is verified against the release's SHA256SUMS before extraction,
# mounting, or installation; a missing entry or hash mismatch aborts cleanly.
# Windows users: run `irm https://obs-rust.com/install.ps1 | iex` in PowerShell.

set -eu

REPO="obs-rust/obs-studio"
SUPPORTED="Linux x86_64, macOS arm64 (Apple Silicon), macOS x86_64 (Intel)"

say() { printf '%s\n' "$*"; }
die() { printf 'obs-studio-rust install: error: %s\n' "$*" >&2; exit 1; }

usage() {
    say "usage: install.sh [--beta] [--version <ver>] [--format appimage|flatpak|deb|rpm] [--dir <path>] [--no-desktop] [--dry-run]"
    say ""
    say "  curl -fsSL https://obs-rust.com/install.sh | sh"
    say "  curl -fsSL https://obs-rust.com/install.sh | sh -s -- --beta"
    say "  curl -fsSL https://obs-rust.com/install.sh | sh -s -- --dry-run"
    say ""
    say "Options:"
    say "  --beta                     install the newest beta prerelease instead of stable"
    say "  --version <ver>            install a pinned release (e.g. 1.0.0 or obs-studio-rust-v1.0.0)"
    say "  --format <fmt>             Linux format: appimage (default), flatpak, deb, or rpm"
    say "  --dir <path>               override install directory (Linux symlink dir or macOS Applications dir)"
    say "  --no-desktop               Linux AppImage: do not write .desktop launcher or icon"
    say "  --allow-unsigned           macOS: skip codesign verification (not recommended)"
    say "  --dry-run                  show what would be fetched and where it would install; change nothing"
    say "  -h, --help                 show this help"
}

channel="${OBS_RUST_CHANNEL:-stable}"
version="${OBS_RUST_VERSION:-}"
format="appimage"
install_dir="${OBS_RUST_INSTALL_DIR:-}"
no_desktop=0
allow_unsigned=0
dry_run=0
case "${OBS_RUST_DRY_RUN:-0}" in
    1|true|TRUE|yes|YES) dry_run=1 ;;
esac

while [ $# -gt 0 ]; do
    case "$1" in
        --beta) channel="beta" ;;
        --version)
            [ $# -ge 2 ] || die "--version requires a value (e.g. --version 1.0.0)"
            version="$2"
            shift
            ;;
        --version=*) version="${1#--version=}" ;;
        --format)
            [ $# -ge 2 ] || die "--format requires one of: appimage, flatpak, deb, rpm"
            format="$2"
            shift
            ;;
        --format=*) format="${1#--format=}" ;;
        --dir)
            [ $# -ge 2 ] || die "--dir requires a directory path"
            install_dir="$2"
            shift
            ;;
        --dir=*) install_dir="${1#--dir=}" ;;
        --no-desktop) no_desktop=1 ;;
        --allow-unsigned) allow_unsigned=1 ;;
        --dry-run) dry_run=1 ;;
        -h|--help) usage; exit 0 ;;
        *) die "unknown option: $1 (try --help)" ;;
    esac
    shift
done

case "$format" in
    appimage|flatpak|deb|rpm) ;;
    *) die "unsupported --format '$format' (expected: appimage, flatpak, deb, or rpm)" ;;
esac

command -v curl >/dev/null 2>&1 || die "curl is required to download OBS-Studio-Rust"

# Loopback-only test base URL override for automated CI tests (never used for remote HTTP).
TEST_BASE_URL="${OBS_RUST_TEST_BASE_URL:-}"
if [ -n "$TEST_BASE_URL" ]; then
    case "$TEST_BASE_URL" in
        http://127.0.0.1:*|http://localhost:*) ;;
        *) die "OBS_RUST_TEST_BASE_URL must be a loopback http://127.0.0.1:<port> URL" ;;
    esac
fi

curl_fetch() {
    url="$1"
    out="$2"
    if [ -n "$TEST_BASE_URL" ]; then
        curl -fsSL -o "$out" "$url"
    elif [ -t 2 ]; then
        curl --proto '=https' --tlsv1.2 -fL --progress-bar -o "$out" "$url"
    else
        curl --proto '=https' --tlsv1.2 -fsSL -o "$out" "$url"
    fi
}

curl_text() {
    url="$1"
    if [ -n "$TEST_BASE_URL" ]; then
        curl -fsSL "$url"
    else
        curl --proto '=https' --tlsv1.2 -fsSL "$url"
    fi
}

# Detect OS and CPU architecture (test overrides only when set explicitly).
raw_os="${OBS_RUST_TEST_UNAME_S:-$(uname -s)}"
raw_arch="${OBS_RUST_TEST_UNAME_M:-$(uname -m)}"

case "$raw_os" in
    MINGW*|MSYS*|CYGWIN*|Windows_NT)
        die "Windows detected. Run in PowerShell instead: irm https://obs-rust.com/install.ps1 | iex"
        ;;
    Linux)
        os="linux"
        case "$raw_arch" in
            x86_64|amd64) arch="x86_64" ;;
            *) die "Linux $raw_arch is not currently packaged (supported: $SUPPORTED)" ;;
        esac
        ;;
    Darwin)
        os="macos"
        case "$raw_arch" in
            arm64|aarch64) arch="arm64" ;;
            x86_64)
                # Detect Apple Silicon running inside a Rosetta x86_64 shell.
                if [ -z "${OBS_RUST_TEST_UNAME_M:-}" ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || printf '0')" = "1" ]; then
                    arch="arm64"
                else
                    arch="x86_64"
                fi
                ;;
            *) die "macOS $raw_arch is not supported (supported: $SUPPORTED)" ;;
        esac
        ;;
    *)
        die "unsupported OS '$raw_os' (supported: $SUPPORTED)"
        ;;
esac

# Normalize and strictly validate release tag.
normalize_tag() {
    v="$1"
    v="${v#obs-studio-rust-}"
    v="${v#v}"
    tag="obs-studio-rust-v$v"
    case "$tag" in
        *[!A-Za-z0-9._-]*|"obs-studio-rust-v")
            die "invalid version '$1' (expected characters: A-Za-z0-9._-)"
            ;;
    esac
    printf '%s' "$tag"
}

resolve_tag() {
    if [ -n "$version" ]; then
        normalize_tag "$version"
        return
    fi
    if [ "$channel" = "beta" ]; then
        # Query newest obs-studio-rust-v* prerelease (skipping the continuous tag).
        json="$(curl_text "https://api.github.com/repos/$REPO/releases?per_page=25")" \
            || die "failed to query GitHub releases for beta channel"
        tag="$(printf '%s\n' "$json" \
            | awk -F'"' '/"tag_name":/ { t=$4 } /"prerelease": true/ { if (t ~ /^obs-studio-rust-v/) { print t; exit } }')"
        [ -n "$tag" ] || die "could not find an obs-studio-rust-v* beta prerelease"
        printf '%s' "$tag"
        return
    fi
    # Resolve stable release via /releases/latest redirect (zero GitHub API rate limit).
    eff="$(curl --proto '=https' --tlsv1.2 -fsSL -I -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest")" \
        || die "failed to resolve latest stable release"
    tag="${eff##*/}"
    case "$tag" in
        obs-studio-rust-v*) printf '%s' "$tag" ;;
        *) die "unexpected latest release tag '$tag' from $eff" ;;
    esac
}

tag="$(resolve_tag)"
ver="${tag#obs-studio-rust-v}"

if [ -n "$TEST_BASE_URL" ]; then
    base_url="$TEST_BASE_URL/$tag"
else
    base_url="https://github.com/$REPO/releases/download/$tag"
fi

if [ "$os" = "linux" ]; then
    os_release_file="${OBS_RUST_TEST_OS_RELEASE:-/etc/os-release}"
    fedora_ver="${OBS_RUST_FEDORA_VERSION:-}"
    if [ "$format" = "rpm" ] && [ -z "$fedora_ver" ] && [ -f "$os_release_file" ]; then
        fedora_id="$(awk -F= '/^ID=/{ gsub(/"/, "", $2); print $2; exit }' "$os_release_file")"
        if [ "$fedora_id" = "fedora" ]; then
            fedora_ver="$(awk -F= '/^VERSION_ID=/{ gsub(/"/, "", $2); print $2; exit }' "$os_release_file")"
        fi
    fi
    case "${fedora_ver:-}" in
        ""|*[!0-9]*) fedora_ver="42" ;;
    esac
    case "$format" in
        appimage) asset="OBS-Studio-Rust-${ver}-linux-${arch}.AppImage" ;;
        flatpak)  asset="OBS-Studio-Rust-${ver}-linux-${arch}.flatpak" ;;
        deb)      asset="OBS-Studio-Rust-${ver}-ubuntu-26.04-${arch}.deb" ;;
        rpm)      asset="OBS-Studio-Rust-${ver}-fedora-${fedora_ver}-${arch}.rpm" ;;
    esac
    data_dir="${XDG_DATA_HOME:-$HOME/.local/share}/obs-studio-rust"
    bin_dir="${install_dir:-$HOME/.local/bin}"
    dest_desc="$data_dir/OBS-Studio-Rust.AppImage (symlink: $bin_dir/obs-studio-rust-gui)"
    if [ "$format" = "flatpak" ]; then
        dest_desc="flatpak --user (io.github.obs_rust.OBSStudioRust)"
    elif [ "$format" = "deb" ]; then
        dest_desc="system apt package (obs-studio-rust-gui)"
    elif [ "$format" = "rpm" ]; then
        dest_desc="system dnf/rpm package (obs-studio-rust-gui)"
    fi
else
    asset="OBS-Studio-Rust-${ver}-macos-${arch}.dmg"
    if [ -n "$install_dir" ]; then
        app_dir="$install_dir"
    elif [ -w /Applications ]; then
        app_dir="/Applications"
    else
        app_dir="$HOME/Applications"
    fi
    dest_desc="$app_dir/OBS-Studio-Rust.app"
fi

asset_url="$base_url/$asset"
sums_url="$base_url/SHA256SUMS"

if [ "$dry_run" -eq 1 ]; then
    say "OBS-Studio-Rust installer (dry-run)"
    say "  Platform:    $os ($arch)"
    say "  Release:     $tag ($channel)"
    say "  Package:     $asset"
    say "  Download:    $asset_url"
    say "  Checksums:   $sums_url"
    say "  Destination: $dest_desc"
    if [ "$os" = "linux" ] && [ "$format" = "appimage" ] && [ -f /etc/NIXOS ]; then
        say "  NixOS note:  use appimage-run or programs.nix-ld.libraries = with pkgs; [ wayland ];"
    fi
    exit 0
fi

umask 077
tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/obs-rust-install.XXXXXX")"
mounted_dmg=""

cleanup() {
    if [ -n "$mounted_dmg" ] && [ -d "$mounted_dmg" ]; then
        hdiutil detach "$mounted_dmg" -force >/dev/null 2>&1 || true
    fi
    rm -rf "$tmp_dir"
}
trap cleanup EXIT INT TERM

sha256_file() {
    file="$1"
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$file" | awk '{print tolower($1)}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$file" | awk '{print tolower($1)}'
    else
        die "neither sha256sum nor shasum is installed; cannot verify download integrity"
    fi
}

say "Fetching SHA256SUMS for $tag..."
sums_file="$tmp_dir/SHA256SUMS"
curl_fetch "$sums_url" "$sums_file" || die "failed to download $sums_url"

expected_sha="$(awk -v name="$asset" '
    $2 == name || $2 == ("./" name) || $2 == ("*" name) { print tolower($1); exit }
' "$sums_file")"

case "$expected_sha" in
    [0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f])
        ;;
    *)
        if [ "$os" = "linux" ] && [ "$format" = "rpm" ]; then
            die "no valid SHA-256 entry for $asset in SHA256SUMS (this release may not publish a Fedora $fedora_ver RPM; use --format appimage, --format flatpak, or build locally with build-aux/fedora/install-fedora.sh)"
        fi
        die "no valid SHA-256 entry for $asset in SHA256SUMS"
        ;;
esac

pkg_file="$tmp_dir/$asset"
say "Downloading $asset..."
curl_fetch "$asset_url" "$pkg_file" || die "failed to download $asset_url"

actual_sha="$(sha256_file "$pkg_file")"
if [ "$actual_sha" != "$expected_sha" ]; then
    die "SHA-256 checksum mismatch for $asset (expected $expected_sha, got $actual_sha)"
fi
say "Verified SHA-256: $actual_sha"

if [ "$os" = "linux" ]; then
    case "$format" in
        appimage)
            mkdir -p "$data_dir" "$bin_dir"
            staged="$data_dir/.OBS-Studio-Rust.AppImage.new.$$"
            cp "$pkg_file" "$staged"
            chmod 755 "$staged"
            mv -f "$staged" "$data_dir/OBS-Studio-Rust.AppImage"
            ln -sfn "$data_dir/OBS-Studio-Rust.AppImage" "$bin_dir/obs-studio-rust-gui"

            if [ "$no_desktop" -eq 0 ]; then
                apps_dir="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
                icon_dir="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps"
                mkdir -p "$apps_dir" "$icon_dir"
                # Best-effort icon extraction from the AppImage (works even without FUSE).
                if (cd "$tmp_dir" && "$data_dir/OBS-Studio-Rust.AppImage" --appimage-extract io.github.obs_rust.OBSStudioRust.png >/dev/null 2>&1); then
                    if [ -f "$tmp_dir/squashfs-root/io.github.obs_rust.OBSStudioRust.png" ]; then
                        cp "$tmp_dir/squashfs-root/io.github.obs_rust.OBSStudioRust.png" "$icon_dir/io.github.obs_rust.OBSStudioRust.png"
                    fi
                fi
                cat > "$apps_dir/io.github.obs_rust.OBSStudioRust.desktop" <<EOF
[Desktop Entry]
Version=1.0
Name=OBS-Studio-Rust
GenericName=Streaming/Recording Software
Comment=Free and Open Source Streaming/Recording Software
Exec=$data_dir/OBS-Studio-Rust.AppImage %U
Icon=io.github.obs_rust.OBSStudioRust
Terminal=false
Type=Application
Categories=AudioVideo;Recorder;
StartupNotify=true
StartupWMClass=obs-studio-rust-gui
EOF
                command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$apps_dir" >/dev/null 2>&1 || true
                command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor" >/dev/null 2>&1 || true
            fi

            say ""
            say "Installed OBS-Studio-Rust ($tag) to $data_dir/OBS-Studio-Rust.AppImage"
            say "Launcher symlink: $bin_dir/obs-studio-rust-gui"
            say "Installs beside upstream OBS; settings live in ~/.config/obs-studio-rust"
            case ":${PATH:-}:" in
                *":$bin_dir:"*) ;;
                *) say "Note: add $bin_dir to your PATH to run 'obs-studio-rust-gui' directly." ;;
            esac
            # The AppImage can lack the browser source (#1865). Ask the file itself,
            # since this script installs any version: its runtime exits 0 and
            # writes nothing when the path is not inside.
            browser="usr/lib/obs-studio-rust/obs-modules/core/obs-browser.so"
            if (cd "$tmp_dir" && "$data_dir/OBS-Studio-Rust.AppImage" --appimage-extract "$browser" >/dev/null 2>&1) &&
                [ ! -e "$tmp_dir/squashfs-root/$browser" ]; then
                beta_flag=""
                [ "$channel" = "beta" ] && beta_flag="--beta "
                say "Note: this AppImage has no browser source. The Flatpak and the .deb (Ubuntu 26.04) include it:"
                say "  curl -fsSL https://obs-rust.com/install.sh | sh -s -- ${beta_flag}--format flatpak"
            fi
            if [ -f /etc/NIXOS ]; then
                say "NixOS note: run via 'appimage-run $data_dir/OBS-Studio-Rust.AppImage' or enable programs.nix-ld with pkgs.wayland."
            fi
            ;;
        flatpak)
            command -v flatpak >/dev/null 2>&1 || die "flatpak is not installed"
            flatpak install --user -y "$pkg_file"
            say ""
            say "Installed Flatpak io.github.obs_rust.OBSStudioRust ($tag)."
            say "Run with: flatpak run io.github.obs_rust.OBSStudioRust"
            ;;
        deb)
            command -v apt-get >/dev/null 2>&1 || die "apt-get is required for --format deb"
            if [ -f /etc/os-release ] && ! grep -q 'VERSION_ID="26.04"' /etc/os-release; then
                say "Warning: the .deb targets Ubuntu 26.04 x86_64 (consider --format appimage on other distros)."
            fi
            if [ "$(id -u)" -eq 0 ]; then
                apt-get install -y "$pkg_file"
            elif command -v sudo >/dev/null 2>&1; then
                sudo apt-get install -y "$pkg_file"
            else
                die "root or sudo is required to install $asset via apt-get"
            fi
            say ""
            say "Installed OBS-Studio-Rust ($tag). Launch with: obs-studio-rust-gui"
            ;;
        rpm)
            if [ -f "$os_release_file" ] && ! grep -q '^ID=fedora$' "$os_release_file"; then
                say "Warning: --format rpm targets Fedora Linux (consider --format appimage or --format flatpak on other distros)."
            fi
            if command -v dnf >/dev/null 2>&1; then
                if [ "$(id -u)" -eq 0 ]; then
                    dnf install -y "$pkg_file"
                elif command -v sudo >/dev/null 2>&1; then
                    sudo dnf install -y "$pkg_file"
                else
                    die "root or sudo is required to install $asset via dnf"
                fi
            elif command -v rpm >/dev/null 2>&1; then
                if [ "$(id -u)" -eq 0 ]; then
                    rpm -Uvh "$pkg_file"
                elif command -v sudo >/dev/null 2>&1; then
                    sudo rpm -Uvh "$pkg_file"
                else
                    die "root or sudo is required to install $asset via rpm"
                fi
            else
                die "dnf or rpm is required for --format rpm"
            fi
            say ""
            say "Installed OBS-Studio-Rust ($tag). Launch with: obs-studio-rust-gui"
            say "Installs beside upstream OBS; settings live in ~/.config/obs-studio-rust"
            ;;
    esac
else
    # macOS .dmg install
    if pgrep -x "OBS-Studio-Rust" >/dev/null 2>&1; then
        die "OBS-Studio-Rust is currently running; please quit it before upgrading"
    fi
    mnt="$tmp_dir/mnt"
    mkdir -p "$mnt"
    hdiutil attach -nobrowse -readonly -quiet -mountpoint "$mnt" "$pkg_file" \
        || die "failed to mount $asset"
    mounted_dmg="$mnt"

    src_app="$mnt/OBS-Studio-Rust.app"
    [ -d "$src_app" ] || die "OBS-Studio-Rust.app not found inside $asset"

    if [ "$allow_unsigned" -eq 0 ]; then
        codesign --verify --deep --strict "$src_app" >/dev/null 2>&1 \
            || die "codesign verification failed for $src_app (pass --allow-unsigned only for trusted local builds)"
    fi

    mkdir -p "$app_dir"
    staged_app="$app_dir/.OBS-Studio-Rust.app.new.$$"
    backup_app="$app_dir/.OBS-Studio-Rust.app.old.$$"
    target_app="$app_dir/OBS-Studio-Rust.app"

    rm -rf "$staged_app" "$backup_app"
    ditto "$src_app" "$staged_app" || die "failed to copy OBS-Studio-Rust.app to $app_dir"
    if [ -d "$target_app" ]; then
        mv "$target_app" "$backup_app"
    fi
    mv "$staged_app" "$target_app"
    rm -rf "$backup_app"

    hdiutil detach "$mounted_dmg" -quiet >/dev/null 2>&1 || hdiutil detach "$mounted_dmg" -force >/dev/null 2>&1 || true
    mounted_dmg=""

    say ""
    say "Installed OBS-Studio-Rust ($tag) to $target_app"
    say "Launch with: open -a \"$target_app\""
    say "Installs beside upstream OBS; settings live in ~/Library/Application Support/obs-studio-rust"
fi
