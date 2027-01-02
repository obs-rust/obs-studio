"""Ubuntu build and zccache summary runner for GitHub Actions (#7595, #7588).

Replaces `.github/scripts/build-ubuntu`, `.github/scripts/utils.zsh/setup_ubuntu`,
`.github/scripts/utils.zsh/setup_zccache`, and the Linux zsh steps in
`.github/actions/build-obs/action.yaml`.
"""

from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path
import argparse
import hashlib
import json
import os
import platform
import re
import shlex
import shutil
import subprocess
import sys
import tempfile

import app_identity_check


ROOT = Path(__file__).resolve().parents[1]
VALID_TARGETS = ("ubuntu-x86_64",)
VALID_CONFIGS = ("Debug", "RelWithDebInfo", "Release", "MinSizeRel")
ZCCACHE_DROP_RE = re.compile(
    r"zccache\[err\]\[R\]: (daemon response failure|broken connection to daemon)"
)
APTFILE_RE = re.compile(r"^package\s+'([^']+)'(?:,\s*bin:\s*'([^']+)')?\s*$")

# libsrt-gnutls-dev, not libsrt-openssl-dev: Ubuntu's FFmpeg (libavformat)
# links libsrt-gnutls.so.1.5, so the SRT output (obs-ffmpeg) must link the
# same library.
UBUNTU_APT_PACKAGES = (
    "build-essential",
    "libglib2.0-dev",
    "extra-cmake-modules",
    "lsb-release",
    "dh-cmake",
    "libcurl4-openssl-dev",
    "libavcodec-dev",
    "libavdevice-dev",
    "libavfilter-dev",
    "libavformat-dev",
    "libavutil-dev",
    "libswresample-dev",
    "libswscale-dev",
    "libjansson-dev",
    "libx11-xcb-dev",
    "libgles2-mesa-dev",
    "libwayland-dev",
    "libpipewire-0.3-dev",
    "libpulse-dev",
    "libx264-dev",
    "libmbedtls-dev",
    "libgl1-mesa-dev",
    "uthash-dev",
    "libsimde-dev",
    "libluajit-5.1-dev",
    "python3-dev",
    "libx11-dev",
    "libxcb-randr0-dev",
    "libxcb-shm0-dev",
    "libxcb-xinerama0-dev",
    "libxcb-composite0-dev",
    "libxinerama-dev",
    "libxcb1-dev",
    "libxcb-xfixes0-dev",
    "swig",
    "libcmocka-dev",
    "libxss-dev",
    "libglvnd-dev",
    "libxkbcommon-dev",
    "libatk1.0-dev",
    "libatk-bridge2.0-dev",
    "libxcomposite-dev",
    "libxdamage-dev",
    "libasound2-dev",
    "libfdk-aac-dev",
    "libfontconfig-dev",
    "libfreetype6-dev",
    "libjack-jackd2-dev",
    "libsndio-dev",
    "libspeexdsp-dev",
    "libudev-dev",
    "libv4l-dev",
    "libva-dev",
    "libvlc-dev",
    "libpci-dev",
    "libdrm-dev",
    "nlohmann-json3-dev",
    "libwebsocketpp-dev",
    "libasio-dev",
    "libqrcodegencpp-dev",
    "libffmpeg-nvenc-dev",
    "librist-dev",
    "libsrt-gnutls-dev",
    "qt6-base-dev",
    "libqt6svg6-dev",
    "qt6-base-private-dev",
    "libvpl-dev",
    "libvpl2",
)


# GitHub's ubuntu-26.04 image sets APT::Architecture-Variants so a CPU with
# AVX2 installs the amd64v3 builds. Their gcc defaults to -march=x86-64-v3 and
# their Scrt1.o marks every executable "x86 ISA needed: x86-64-v3", so the
# amd64 .deb would refuse to start on older CPUs (#8443). amd64v1 is baseline.
BASELINE_VARIANT_CONF = Path("/etc/apt/apt.conf.d/99obs-rust-baseline-variant")
BASELINE_VARIANT = 'APT::Architecture-Variants "amd64v1";\n'
# Debian's switch for package scripts: exit code 101 means "do not start or
# restart this service". The upgrade below reaches the image's own services, and
# its systemd stops answering halfway, so a restart fails the build (#8481).
SERVICE_POLICY = Path("/usr/sbin/policy-rc.d")
NO_SERVICE_STARTS = "#!/bin/sh\nexit 101\n"
# Installed packages whose compiler defaults, start files or static archives
# end up in the binaries we build: compilers, binutils and every -dev package.
BUILD_INPUT_PACKAGE_RE = re.compile(
    r"^(?:.+-dev(?:-bin)?"
    r"|(?:gcc|g\+\+|cpp)(?:-\d+)?(?:-x86-64-linux-gnu)?"
    r"|libc6|libgcc-s1|libstdc\+\+6"
    r"|(?:lib)?binutils.*|libctf.*|libsframe.*|libgprofng.*"
    r"|lib(?:asan|tsan|lsan|ubsan|hwasan|itm|atomic|quadmath|gomp|cc1)\d*)$"
)
# Macros gcc defines only when it targets above x86-64-baseline.
ABOVE_BASELINE_MACROS = ("__SSE4_2__", "__POPCNT__", "__AVX__", "__AVX2__", "__BMI2__", "__FMA__")


def log_group(title: str | None = None) -> None:
    if title:
        print(f"::group::{title}", flush=True)
    else:
        print("::endgroup::", flush=True)


def run_checked(cmd: list[str], *, cwd: Path | None = None, env: dict[str, str] | None = None) -> None:
    subprocess.run(cmd, cwd=cwd, env=env, check=True)


def run_streaming(cmd: list[str], *, cwd: Path | None = None, env: dict[str, str] | None = None) -> tuple[int, str]:
    with subprocess.Popen(
        cmd,
        cwd=cwd,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
    ) as proc:
        assert proc.stdout is not None
        chunks: list[str] = []
        for line in proc.stdout:
            sys.stdout.write(line)
            sys.stdout.flush()
            chunks.append(line)
        return proc.wait(), "".join(chunks)


def clear_zccache_cooldown_markers(cache_dir: Path) -> None:
    if not cache_dir.is_dir():
        return
    for pattern in ("v*/daemon-*.lock.spawn-failed", "v*/daemon.running-process.json"):
        for marker in cache_dir.glob(pattern):
            try:
                marker.unlink()
            except OSError:
                pass


def run_cmake_build_with_zccache_retry(
    cmd: list[str],
    *,
    cwd: Path | None = None,
    env: dict[str, str] | None = None,
    stop_cmd: list[str] | None = None,
) -> int:
    run_env = dict(os.environ if env is None else env)
    rc, output = run_streaming(cmd, cwd=cwd, env=run_env)
    if rc == 0 or not ZCCACHE_DROP_RE.search(output):
        return rc

    sys.stderr.write(
        "::warning::zccache daemon dropped a compile; retrying once without the cache (#7588)\n"
    )
    sys.stderr.flush()
    stop = stop_cmd if stop_cmd is not None else ["zccache", "stop"]
    try:
        subprocess.run(stop, env=run_env, check=False)
    except OSError:
        pass
    cache_dir = run_env.get("ZCCACHE_CACHE_DIR")
    if cache_dir:
        clear_zccache_cooldown_markers(Path(cache_dir))

    retry_env = dict(run_env)
    retry_env["ZCCACHE_DISABLE"] = "1"
    retry_rc, _ = run_streaming(cmd, cwd=cwd, env=retry_env)
    return retry_rc


def parse_os_release(path: Path = Path("/etc/os-release")) -> dict[str, str]:
    values: dict[str, str] = {}
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, val = line.split("=", 1)
        values[key] = val.strip().strip('"')
    return values


def version_tuple(version: str) -> tuple[int, ...]:
    return tuple(int(part) for part in version.split(".") if part.isdigit())


def parse_aptfile(path: Path) -> list[tuple[str, str]]:
    entries: list[tuple[str, str]] = []
    for raw in path.read_text(encoding="utf-8").splitlines():
        match = APTFILE_RE.match(raw.strip())
        if not match:
            continue
        pkg, binary = match.group(1), match.group(2) or match.group(1)
        entries.append((pkg, binary))
    return entries


def packages_to_reinstall_as_baseline(dpkg_rows: str) -> list[str]:
    """The build-input packages installed as a non-baseline variant, from
    `dpkg-query -W` rows of package name and Architecture-Variant."""
    packages: list[str] = []
    for row in dpkg_rows.splitlines():
        name, _, variant = row.strip().partition(" ")
        if variant.strip() and BUILD_INPUT_PACKAGE_RE.match(name):
            packages.append(name)
    return sorted(set(packages))


@contextmanager
def no_service_starts(env: dict[str, str]) -> Iterator[None]:
    """Package scripts start no service in this block. Keeps a policy that is already there."""
    if SERVICE_POLICY.exists():
        yield
        return
    try:
        subprocess.run(
            ["sudo", "tee", str(SERVICE_POLICY)],
            input=NO_SERVICE_STARTS,
            text=True,
            stdout=subprocess.DEVNULL,
            env=env,
            check=True,
        )
        run_checked(["sudo", "chmod", "755", str(SERVICE_POLICY)], env=env)
        yield
    finally:
        run_checked(["sudo", "rm", "-f", str(SERVICE_POLICY)], env=env)


def pin_baseline_apt_variant(env: dict[str, str]) -> None:
    """Build the amd64 .deb with the baseline variant of the toolchain (#8443)."""
    if platform.machine() != "x86_64":
        return
    rows = subprocess.run(
        ["dpkg-query", "-W", "-f=${Package} ${Architecture-Variant}\n"],
        capture_output=True,
        text=True,
        check=False,
        env=env,
    ).stdout
    if not any(row.strip().partition(" ")[2].strip() for row in rows.splitlines()):
        return
    log_group("Pin apt to the baseline amd64 variant (#8443)")
    try:
        subprocess.run(
            ["sudo", "tee", str(BASELINE_VARIANT_CONF)],
            input=BASELINE_VARIANT,
            text=True,
            stdout=subprocess.DEVNULL,
            env=env,
            check=True,
        )
        run_checked(["sudo", "apt-get", "update", "-qq"], env=env)
        packages = packages_to_reinstall_as_baseline(rows)
        if packages:
            with no_service_starts(env):
                run_checked(
                    ["sudo", "apt-get", "install", "-y", "--no-install-recommends", "--reinstall", *packages],
                    env=env,
                )
    finally:
        log_group()


def check_baseline_toolchain(env: dict[str, str]) -> None:
    """Fail when the compilers target more than x86-64-baseline or link an
    executable marked as needing more (#8443)."""
    if platform.machine() != "x86_64":
        return
    for compiler_var, default, lang in (("CC", "cc", "c"), ("CXX", "c++", "c++")):
        command = shlex.split(env.get(compiler_var) or default)
        compiler = " ".join(command)
        macros = subprocess.run(
            [*command, "-dM", "-E", "-x", lang, os.devnull], capture_output=True, text=True, env=env, check=True
        ).stdout.split()
        above = [macro for macro in ABOVE_BASELINE_MACROS if macro in macros]
        if above:
            raise RuntimeError(f"{compiler} targets more than x86-64-baseline by default: {' '.join(above)} (#8443)")
        with tempfile.TemporaryDirectory(prefix="obs-isa-probe-") as scratch:
            source = Path(scratch) / f"probe.{'c' if lang == 'c' else 'cpp'}"
            source.write_text("int main(void) { return 0; }\n", encoding="utf-8")
            probe = Path(scratch) / "probe"
            run_checked([*command, str(source), "-o", str(probe)], env=env)
            app_identity_check.check_x86_isa_baseline(app_identity_check.elf_notes(Path(scratch)))


def check_ubuntu_requirements(project_root: Path, env: dict[str, str]) -> None:
    log_group("Check Ubuntu build requirements")
    try:
        os_release = Path("/etc/os-release")
        if not os_release.is_file():
            raise RuntimeError("Unable to determine local Linux distribution, but Ubuntu is required.")
        info = parse_os_release(os_release)
        if info.get("NAME") != "Ubuntu":
            raise RuntimeError(f"Not running on Ubuntu (got {info.get('NAME')!r}).")
        if version_tuple(info.get("VERSION_ID", "0")) < (24, 4):
            raise RuntimeError(f"Ubuntu >= 24.04 required (got {info.get('VERSION_ID')!r}).")

        run_checked(["sudo", "apt-get", "update", "-qq"], env=env)
        missing: list[str] = []
        for pkg, binary in parse_aptfile(project_root / ".github/scripts/.Aptfile"):
            present = Path(binary).is_file() if "/" in binary else shutil.which(binary, path=env.get("PATH"))
            if not present:
                missing.append(pkg)
        if missing:
            run_checked(["sudo", "apt-get", "-y", "--no-install-recommends", "install", *missing], env=env)
    finally:
        log_group()


def setup_zccache(project_root: Path, env: dict[str, str]) -> None:
    zccache_bin = Path.home() / ".local/bin"
    installer = project_root / "rust/tools/linux-validate/install_zccache.py"
    run_checked(["uv", "run", "--no-project", str(installer), str(zccache_bin)], env=env)
    env["PATH"] = f"{zccache_bin}{os.pathsep}{env.get('PATH', '')}"
    github_path = env.get("GITHUB_PATH")
    if github_path:
        with Path(github_path).open("a", encoding="utf-8") as fh:
            fh.write(f"{zccache_bin}\n")
    default_cache = Path(env.get("GITHUB_WORKSPACE") or str(Path.home())) / ".zccache"
    env["ZCCACHE_CACHE_DIR"] = env.get("ZCCACHE_CACHE_DIR") or str(default_cache)


def resolve_cef_spec(presets: dict, target: str) -> dict[str, str]:
    dep_preset = next(
        (p for p in presets.get("configurePresets", []) if p.get("name") == "dependencies"),
        None,
    )
    if not dep_preset:
        raise ValueError("No dependencies preset found in CMakePresets.json")
    cef = dep_preset["vendor"]["obsproject.com/obs-studio"]["dependencies"]["cef"]
    version = str(cef.get("versions", {}).get(target) or cef["version"])
    release = str(cef.get("releases", {}).get(target) or version)
    base_url = re.sub(r"/[^/]+$", f"/{release}", cef["baseUrl"])
    linux_target = target.replace("ubuntu-", "linux_", 1)
    revision = (cef.get("revision") or {}).get(target) or ""
    rev_suffix = f"_v{revision}" if revision else ""
    filename = f"cef_binary_{version}_{linux_target}{rev_suffix}.tar.xz"
    target_dir = f"cef_binary_{version}_{linux_target}"
    return {
        "version": version,
        "release": release,
        "base_url": base_url,
        "label": cef["label"],
        "hash": cef["hashes"][target],
        "filename": filename,
        "target_dir": target_dir,
        "url": f"{base_url}/{filename}",
    }


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def setup_ubuntu_deps(project_root: Path, target: str, env: dict[str, str]) -> Path:
    presets = json.loads((project_root / "CMakePresets.json").read_text(encoding="utf-8"))
    spec = resolve_cef_spec(presets, target)
    deps_dir = project_root / ".deps"
    deps_dir.mkdir(parents=True, exist_ok=True)
    archive = deps_dir / spec["filename"]
    extract_dir = deps_dir / spec["target_dir"]

    log_group("Setting up pre-built Chromium Embedded Framework...")
    try:
        run_checked(["curl", "--show-error", "--silent", "--location", "-O", spec["url"]], cwd=deps_dir, env=env)
        actual = sha256_file(archive)
        if actual != spec["hash"]:
            raise RuntimeError(
                f"Checksum of downloaded {spec['label']} mismatch: expected {spec['hash']}, got {actual}"
            )
        extract_dir.mkdir(parents=True, exist_ok=True)
        tar_env = dict(env)
        tar_env["XZ_OPT"] = "-T0"
        run_checked(["tar", "--strip-components", "1", "-xJf", str(archive)], cwd=extract_dir, env=tar_env)
    finally:
        log_group()

    log_group("Installing obs-studio build dependencies from apt...")
    try:
        run_checked(
            ["sudo", "apt-get", "install", "-y", "--no-install-recommends", *UBUNTU_APT_PACKAGES],
            env=env,
        )
    finally:
        log_group()
    return extract_dir


def build_cmake_configure_args(
    project_root: Path, cef_dir: Path, rust_libobs: str, debug: bool
) -> list[str]:
    if rust_libobs not in ("", "ON", "OFF"):
        raise ValueError(f"ENABLE_RUST_LIBOBS must be ON or OFF (got {rust_libobs!r})")
    args = [
        "/usr/bin/cmake",
        "-S",
        str(project_root),
        "--preset",
        "ubuntu-ci",
        "-DENABLE_BROWSER:BOOL=ON",
        "-DENABLE_VST3:BOOL=ON",
        f"-DCEF_ROOT_DIR:PATH={cef_dir}",
    ]
    if debug:
        args.append("--debug-output")
    if rust_libobs:
        args.append(f"-DENABLE_RUST_LIBOBS:BOOL={rust_libobs}")
    if rust_libobs == "ON":
        args.append("-DCMAKE_INSTALL_PREFIX:PATH=/usr")
    return args


def cmd_build(args: argparse.Namespace) -> int:
    project_root = Path(args.project_root).resolve()
    env = dict(os.environ)
    env["CLICOLOR_FORCE"] = "1"
    if not args.skip_fetch:
        run_checked(["git", "fetch", "origin", "--no-tags", "--no-recurse-submodules", "-q"], cwd=project_root, env=env)

    pin_baseline_apt_variant(env)
    check_ubuntu_requirements(project_root, env)
    setup_zccache(project_root, env)
    cef_dir = setup_ubuntu_deps(project_root, args.target, env)
    check_baseline_toolchain(env)

    rust_libobs = env.get("ENABLE_RUST_LIBOBS", "")
    debug = args.debug or bool(env.get("RUNNER_DEBUG"))
    build_dir = f"build_{args.target.split('-', 1)[0]}"

    log_group("Configuring obs-studio...")
    try:
        run_checked(build_cmake_configure_args(project_root, cef_dir, rust_libobs, debug), cwd=project_root, env=env)
    finally:
        log_group()

    build_cmd = ["/usr/bin/cmake", "--build", build_dir, "--config", args.config, "--parallel"]
    if debug:
        build_cmd.append("--verbose")
    log_group("Building obs-studio...")
    try:
        rc = run_cmake_build_with_zccache_retry(build_cmd, cwd=project_root, env=env)
    finally:
        log_group()
    if rc != 0:
        return rc

    install_prefix = project_root / build_dir / "install" / args.config
    install_cmd = ["/usr/bin/cmake", "--install", build_dir, "--prefix", str(install_prefix)]
    if debug:
        install_cmd.append("--verbose")
    log_group("Installing obs-studio...")
    try:
        run_checked(install_cmd, cwd=project_root, env=env)
    finally:
        log_group()
    return 0


def write_zccache_summary(
    *,
    target: str,
    runner_os: str,
    summary_path: Path | None,
    zccache_cmd: list[str] | None,
) -> int:
    if not zccache_cmd:
        return 0
    status = subprocess.run([*zccache_cmd, "status"], capture_output=True, text=True, check=False)
    subprocess.run([*zccache_cmd, "stop"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
    if status.returncode != 0:
        print(f"::warning::zccache status exited {status.returncode}; skipping zccache summary", flush=True)
        return 0
    lines = status.stdout.splitlines()
    for line in lines:
        print(line, flush=True)
    if summary_path is not None:
        block = f"### {runner_os} zccache Stats ({target})\n```\n" + "\n".join(lines) + "\n```\n"
        with summary_path.open("a", encoding="utf-8") as fh:
            fh.write(block)
    return 0


def cmd_summary(args: argparse.Namespace) -> int:
    zccache_bin = shutil.which("zccache")
    summary_env = os.environ.get("GITHUB_STEP_SUMMARY")
    return write_zccache_summary(
        target=args.target,
        runner_os=os.environ.get("RUNNER_OS", "Linux"),
        summary_path=Path(summary_env) if summary_env else None,
        zccache_cmd=[zccache_bin] if zccache_bin else None,
    )


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Ubuntu build and zccache summary runner")
    sub = parser.add_subparsers(dest="subcommand", required=True)

    p_build = sub.add_parser("build", help="Configure, build, and install obs-studio on Ubuntu")
    p_build.add_argument("--target", choices=VALID_TARGETS, default="ubuntu-x86_64")
    p_build.add_argument("--config", choices=VALID_CONFIGS, default="RelWithDebInfo")
    p_build.add_argument("--debug", action="store_true")
    p_build.add_argument("--skip-fetch", action="store_true")
    p_build.add_argument("--project-root", default=str(ROOT))

    p_summary = sub.add_parser("summary", help="Flush zccache and append stats to GITHUB_STEP_SUMMARY")
    p_summary.add_argument("--target", required=True)
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    if args.subcommand == "build":
        return cmd_build(args)
    return cmd_summary(args)


if __name__ == "__main__":
    raise SystemExit(main())
