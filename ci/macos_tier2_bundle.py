#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.14"
# ///
"""Run-only macOS Tier 2 bundle (#5009).

Linux cross-builds and signs every CMake/CTest artifact (`ci/cmocka_link_check.py
--alias mac-arm64` or `--alias mac-x64`). `stage` copies that run closure, with
the pinned dependency dylibs and Qt frameworks, into a sealed bundle;
`ci/macos_test_workspace.py pack/unpack` transports it. Execution runs the
unchanged CTest registry twice (C reference OFF, then hybrid libobs ON) on:
  - native macOS (`run`)
  - headless Linux Darling (`run --arch x86_64 --darling`) for Tier 1 tests
  - ephemeral x86_64 Darwin KVM (`run --arch x86_64 --kvm`) for Tier 2 fallout
"""
from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import re
import shlex
import shutil
import socket
import subprocess
import sys
import tarfile
import time
import tomllib
import urllib.error
import urllib.parse
import urllib.request
import uuid
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import cmocka_link_check
import macos_test_artifact

ROOT = Path(__file__).resolve().parents[1]
TIERS_MANIFEST = ROOT / "ci" / "macos_execution_tiers.toml"
SUPPORTED_ARCHES = ("arm64", "x86_64")
DEFAULT_DARLING_JOBS = 8
DEFAULT_KVM_IMAGE = "etasdemir/osx-container:ventura"
DEFAULT_KVM_EXECD_PORT = 10022
DEFAULT_KVM_HOST_PORT = 50922
DEFAULT_KVM_QMP_PORT = 4444
EXCLUDED_PARTS = {"CMakeFiles", "compiler-cache", "cargo", "corrosion", "_deps", "obs-preflight-cargo", "soldr-tools",
                  "modules-cache", "module-cache", "toolchain-wrappers"}
EXCLUDED_SUFFIXES = (".o", ".a", ".obj", ".pcm", ".swiftmodule", ".pch", ".gch")


def sha256(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def dependency_roots(root: Path) -> tuple[Path, Path]:
    libs = sorted((root / ".deps").glob("obs-deps-*-universal/lib"))
    qt = sorted((root / ".deps").glob("obs-deps-qt6-*-universal/lib"))
    libs = [path for path in libs if "qt6" not in path.parent.name]
    if len(libs) != 1 or len(qt) != 1:
        raise ValueError("need exactly one prebuilt dependency tree and one Qt tree under .deps")
    return libs[0], qt[0]


def selected_files(root: Path, work: Path) -> list[Path]:
    libs, qt = dependency_roots(root)
    files: list[Path] = []
    for path in sorted(work.rglob("*")):
        relative = path.relative_to(work)
        if (path.is_dir() or EXCLUDED_PARTS & set(relative.parts) or path.suffix in EXCLUDED_SUFFIXES
                or relative.parts[0].startswith(".ninja") or relative.name in ("build.ninja", "CMakeCache.txt")):
            continue
        files.append(path)
    for tree in (libs, qt, qt.parent / "plugins"):
        files.extend(path for path in sorted(tree.rglob("*")) if path.is_file() or path.is_symlink())
    return files


def selected_directories(work: Path) -> list[Path]:
    """Directories CMake created at configure time (fixture and working directories), even empty."""
    return [path for path in sorted(work.rglob("*"))
            if path.is_dir() and not path.is_symlink()
            and not EXCLUDED_PARTS & set(path.relative_to(work).parts)]


def stage(root: Path, work: Path, output: Path, *, source_sha: str, arch: str = "arm64") -> dict:
    """Seal the signed run closure; refuse unsigned images or an empty registry."""
    if arch not in SUPPORTED_ARCHES:
        raise ValueError(f"unsupported arch: {arch}")
    registry = (work / "ctest-registry.txt").read_text()
    total = re.search(r"Total Tests: (\d+)", registry)
    if not total or int(total.group(1)) == 0:
        raise ValueError("empty CTest registry")
    if arch == "x86_64":
        shim = work / "libdarling_obs_shim.dylib"
        if not shim.is_file() and (root / "ci" / "darling_obs_shim.c").is_file() and shutil.which("soldr"):
            build_darling_shim(root, shim)
    cmocka_link_check.verify_signed_images(work, arch=arch)
    if output.exists():
        raise ValueError(f"bundle output already exists: {output}")
    files: dict[str, str] = {}
    directories = [path.relative_to(root).as_posix() for path in selected_directories(work)]
    for relative in directories:
        (output / relative).mkdir(parents=True, exist_ok=True)
    for path in selected_files(root, work):
        relative = path.relative_to(root)
        target = output / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        if path.is_symlink():
            target.symlink_to(os.readlink(path))
            continue
        target.write_bytes(path.read_bytes())
        target.chmod(path.stat().st_mode & 0o777)
        files[relative.as_posix()] = sha256(target)
    manifest = {"schema": 1, "arch": arch, "source_sha": source_sha, "root": str(root), "work": work.name,
                "files": files, "directories": directories, "tests": int(total.group(1))}
    (output / "manifest.json").write_text(json.dumps(manifest, indent=1, sort_keys=True) + "\n")
    return manifest


def verify(directory: Path, *, source_sha: str) -> dict:
    """Check the seal: source, every file hash, no missing or extra regular file."""
    manifest = json.loads((directory / "manifest.json").read_text())
    if manifest.get("schema") != 1 or manifest.get("source_sha") != source_sha:
        raise ValueError(f"bundle source {manifest.get('source_sha')} is not {source_sha}")
    present = {p.relative_to(directory).as_posix() for p in directory.rglob("*")
               if p.is_file() and not p.is_symlink() and p.name != "manifest.json"}
    expected = set(manifest["files"])
    if expected - present:
        raise ValueError(f"missing bundle files: {sorted(expected - present)[:5]}")
    if present - expected:
        raise ValueError(f"extra bundle files: {sorted(present - expected)[:5]}")
    for relative, digest in manifest["files"].items():
        if sha256(directory / relative) != digest:
            raise ValueError(f"hash mismatch: {relative}")
    return manifest


# Configures and compiles a fixture while it runs (check_core_module_manifest_source.cmake):
# a native-only residue (#5848) that rust-tier2-macos runs from its own CMake tree.
RUNTIME_COMPILED_TESTS = "^test_core_module_manifest_source$"
TEST_TIMEOUT_SECONDS = "300"


def load_execution_tiers(path: Path = TIERS_MANIFEST) -> dict:
    """Load the machine-readable Darling/KVM/hosted macOS tier partition manifest."""
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    if data.get("schema") != 1:
        raise ValueError(f"unsupported execution tier manifest schema: {data.get('schema')}")
    return data


def _exact_name_regex(names: list[str]) -> str:
    escaped = "|".join(re.escape(name) for name in sorted(set(names)))
    return f"^({escaped})$"


def darling_exclude_regex(tiers: dict | None = None, *, tiers_path: Path = TIERS_MANIFEST) -> str:
    """CTest -E regex excluding Tier 2 KVM fallout and Tier 3 hosted macOS tests."""
    manifest = tiers if tiers is not None else load_execution_tiers(tiers_path)
    tier2 = [entry["name"] for entry in manifest.get("tier2_kvm", {}).get("ctest", [])]
    tier3 = [entry["name"] for entry in manifest.get("tier3_hosted_macos", {}).get("ctest", [])]
    excluded = sorted(set(["test_core_module_manifest_source", *tier2, *tier3]))
    return _exact_name_regex(excluded)


def kvm_include_regex(tiers: dict | None = None, *, tiers_path: Path = TIERS_MANIFEST) -> str:
    """CTest -R regex selecting ONLY the explicitly declared Tier 2 KVM fallout tests."""
    manifest = tiers if tiers is not None else load_execution_tiers(tiers_path)
    tier2 = [entry["name"] for entry in manifest.get("tier2_kvm", {}).get("ctest", [])]
    if not tier2:
        raise ValueError("tier2_kvm.ctest is empty; nothing to execute under KVM")
    return _exact_name_regex(tier2)


def ctest_command(work: Path, jobs: int, *, exclude_regex: str | None = None,
                  include_regex: str | None = None) -> list[str]:
    command = ["ctest", "--test-dir", str(work), "--output-on-failure", "-j", str(jobs),
               "--timeout", TEST_TIMEOUT_SECONDS]
    if include_regex is not None:
        command.extend(["-R", include_regex])
    if exclude_regex is not None:
        command.extend(["-E", exclude_regex])
    elif include_regex is None:
        command.extend(["-E", RUNTIME_COMPILED_TESTS])
    return command


def ctest_plan(work: Path, *, exclude_regex: str | None = None,
               include_regex: str | None = None) -> list[dict]:
    command = ["ctest", "--test-dir", str(work), "--show-only=json-v1"]
    if include_regex is not None:
        command.extend(["-R", include_regex])
    if exclude_regex is not None:
        command.extend(["-E", exclude_regex])
    stdout = subprocess.run(command, capture_output=True, text=True, check=True).stdout
    return json.loads(stdout)["tests"]


def suite_environment(root: Path, work: Path, variant: str, *, core_directory: Path | None = None) -> dict[str, str]:
    """dyld environment: the selected libobs.framework first, then Qt; dylibs and sanitizer runtime."""
    libs, qt = dependency_roots(root)
    core = core_directory or (work / "libobs-c-reference" if variant == "OFF" else work / "libobs")
    env = dict(os.environ)
    env["DYLD_LIBRARY_PATH"] = os.pathsep.join([str(work / "sanitizer-runtimes"), str(libs)])
    env["DYLD_FRAMEWORK_PATH"] = os.pathsep.join([str(core), str(qt)])
    env["QT_PLUGIN_PATH"] = str(qt.parent / "plugins")
    return env


def run_suites(root: Path, work_name: str, *, jobs: int, include_regex: str | None = None) -> None:
    """Execute the existing CTest registry once per libobs variant."""
    work = root / work_name
    for variant in ("OFF", "ON"):
        print(f"== [{variant}] ctest", flush=True)
        result = subprocess.run(ctest_command(work, jobs, include_regex=include_regex),
                                env=suite_environment(root, work, variant))
        if result.returncode:
            sys.exit(result.returncode)


def build_darling_shim(root: Path, output: Path, *, env: dict[str, str] | None = None) -> Path:
    """Compile and verify `ci/darling_obs_shim.c` as an ad-hoc signed x86_64 Mach-O dylib."""
    source = root / "ci" / "darling_obs_shim.c"
    if not source.is_file():
        raise FileNotFoundError(source)
    run_env = dict(os.environ) if env is None else dict(env)
    cc = subprocess.run(["soldr", "cc", "--target", "x86_64-apple-darwin", "--print-cc"],
                        cwd=root, env=run_env, capture_output=True, text=True, check=True).stdout.strip()
    sysroot = subprocess.run(["soldr", "cc", "--target", "x86_64-apple-darwin", "--print-sysroot"],
                             cwd=root, env=run_env, capture_output=True, text=True, check=True).stdout.strip()
    output.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        [cc, "-dynamiclib", "-isysroot", sysroot, "-mmacosx-version-min=13.0",
         "-Wl,-adhoc_codesign", "-framework", "CoreFoundation", "-o", str(output), str(source)],
        cwd=root, env=run_env, check=True,
    )
    macos_test_artifact.verify_macho(output, allowed_filetypes=(6,), arch="x86_64")
    return output


def darling_suite_overrides(root: Path, work: Path, variant: str, shim: Path) -> dict[str, str]:
    """dyld + Qt + Darling preload overrides propagated inside `darling shell`."""
    libs, qt = dependency_roots(root)
    core = work / "libobs-c-reference" if variant == "OFF" else work / "libobs"
    return {
        "DYLD_LIBRARY_PATH": os.pathsep.join([str(work / "sanitizer-runtimes"), str(libs)]),
        "DYLD_FRAMEWORK_PATH": os.pathsep.join([str(core), str(qt)]),
        "QT_PLUGIN_PATH": str(qt.parent / "plugins"),
        "QT_QPA_PLATFORM": "offscreen",
        "DYLD_FORCE_FLAT_NAMESPACE": "1",
        "DYLD_INSERT_LIBRARIES": str(shim),
    }


def _ctest_test_env(test: dict, base_overrides: dict[str, str]) -> dict[str, str]:
    props = {prop["name"]: prop["value"] for prop in test.get("properties", [])}
    overrides = dict(base_overrides)
    for item in props.get("ENVIRONMENT", []):
        key, _, value = item.partition("=")
        if key:
            overrides[key] = value
    for item in props.get("ENVIRONMENT_MODIFICATION", []):
        key, _, operation = item.partition("=")
        action, _, value = operation.partition(":")
        if action == "path_list_prepend" and key:
            existing = overrides.get(key)
            overrides[key] = f"{value}{os.pathsep}{existing}" if existing else value
    return overrides


def run_darling_test(test: dict, base_overrides: dict[str, str], host_env: dict[str, str],
                     *, timeout: int = int(TEST_TIMEOUT_SECONDS)) -> tuple[str, str, float, str]:
    props = {prop["name"]: prop["value"] for prop in test.get("properties", [])}
    command = test["command"]
    cwd = Path(props.get("WORKING_DIRECTORY") or str(Path(command[0]).parent))
    overrides = _ctest_test_env(test, base_overrides)
    test_timeout = int(props.get("TIMEOUT", timeout))
    darling_cmd = macos_test_artifact.darling_shell_command(command, cwd, overrides)
    started = time.monotonic()
    try:
        result = subprocess.run(darling_cmd, env=host_env, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                text=True, errors="replace", timeout=test_timeout)
        code, output = result.returncode, result.stdout
    except subprocess.TimeoutExpired as exc:
        raw = exc.output.decode("utf-8", errors="replace") if isinstance(exc.output, bytes) else (exc.output or "")
        code, output = 124, f"timeout after {test_timeout}s\n{raw}"
    if "SKIP_RETURN_CODE" in props and code == int(props["SKIP_RETURN_CODE"]):
        return test["name"], "skip", time.monotonic() - started, output
    passed = (code != 0) if props.get("WILL_FAIL") else (code == 0)
    return test["name"], "pass" if passed else "fail", time.monotonic() - started, output


def run_darling_suites(root: Path, work_name: str, *, jobs: int = DEFAULT_DARLING_JOBS,
                       tiers_path: Path = TIERS_MANIFEST, shim_path: Path | None = None,
                       darling_prefix: Path | None = None) -> None:
    """Execute Tier 1 Darling CTest partition in parallel for OFF and ON libobs."""
    work = root / work_name
    tiers = load_execution_tiers(tiers_path)
    exclude_re = darling_exclude_regex(tiers)
    tests = ctest_plan(work, exclude_regex=exclude_re)
    if not tests:
        raise ValueError("Darling Tier 1 CTest plan is empty")
    bundled_shim = work / "libdarling_obs_shim.dylib"
    if shim_path is not None:
        macos_test_artifact.verify_macho(shim_path, allowed_filetypes=(6,), arch="x86_64")
        shim = shim_path
    elif bundled_shim.is_file():
        macos_test_artifact.verify_macho(bundled_shim, allowed_filetypes=(6,), arch="x86_64")
        shim = bundled_shim
    else:
        shim = build_darling_shim(root, bundled_shim)
    prefix = macos_test_artifact.ensure_darling_prefix(root, darling_prefix)
    host_env = macos_test_artifact.darling_host_env(prefix)
    for variant in ("OFF", "ON"):
        print(f"== [{variant}] darling ctest ({len(tests)} tests, {jobs}x parallel)", flush=True)
        overrides = darling_suite_overrides(root, work, variant, shim)
        with ThreadPoolExecutor(max_workers=jobs) as pool:
            results = list(pool.map(lambda test: run_darling_test(test, overrides, host_env), tests))
        failures = [item for item in results if item[1] == "fail"]
        for name, _, elapsed, output in failures:
            print(f"FAIL [{variant}] {name} ({elapsed:.2f}s):\n{output}", flush=True)
        if failures:
            sys.exit(1)


class MacExecdClient:
    """HTTP PUT/POST client for `mac-execd` inside a Darwin KVM guest."""

    def __init__(self, base_url: str) -> None:
        self.base_url = base_url.rstrip("/")

    def wait_ready(self, *, timeout_s: float = 180.0, poll_s: float = 0.5) -> None:
        deadline = time.monotonic() + timeout_s
        last_error = "no response"
        while time.monotonic() < deadline:
            try:
                with urllib.request.urlopen(f"{self.base_url}/health", timeout=5.0) as response:
                    if response.status == 200:
                        return
            except (urllib.error.URLError, OSError) as exc:
                last_error = str(exc)
            time.sleep(poll_s)
        raise TimeoutError(f"mac-execd at {self.base_url} did not become ready within {timeout_s}s: {last_error}")

    def upload(self, name: str, payload: bytes, *, timeout_s: float = 120.0) -> None:
        quoted = urllib.parse.quote(name.lstrip("/"), safe="")
        request = urllib.request.Request(
            f"{self.base_url}/file/{quoted}",
            data=payload,
            method="PUT",
            headers={"Content-Type": "application/octet-stream"},
        )
        with urllib.request.urlopen(request, timeout=timeout_s) as response:
            if response.status not in (200, 201, 204):
                raise RuntimeError(f"mac-execd PUT /file/{name} failed with HTTP {response.status}")

    def exec(self, command: str, *, env: dict[str, str] | None = None,
             cwd: str = "/tmp", timeout: int = int(TEST_TIMEOUT_SECONDS)) -> dict:
        prefix = f"cd {shlex.quote(cwd)} && "
        if env:
            exports = " ".join(f"{key}={shlex.quote(value)}" for key, value in sorted(env.items()))
            script = f"{prefix}env {exports} /bin/sh -c {shlex.quote(command)}"
        else:
            script = f"{prefix}{command}"
        request = urllib.request.Request(
            f"{self.base_url}/exec",
            data=script.encode("utf-8"),
            method="POST",
            headers={"Content-Type": "text/plain; charset=utf-8"},
        )
        with urllib.request.urlopen(request, timeout=timeout + 30) as response:
            output = response.read().decode("utf-8", errors="replace")
            header_code = response.headers.get("X-Exit-Code")
        if header_code is None:
            raise ValueError(f"mac-execd /exec response missing X-Exit-Code header: {output[:200]}")
        return {"exit_code": int(header_code.strip()), "stdout": output, "stderr": ""}


def kvm_backing_image(recovery_dir: Path) -> Path | None:
    for candidate in ("mac_hdd_ng.qcow2", "mac_hdd_ng.img", "base.qcow2"):
        path = recovery_dir / candidate
        if path.is_file():
            return path
    return None


def qcow2_virtual_size(image: Path) -> int:
    """Read the virtual size from a qcow2 header (magic at 0, big-endian size at 24).

    `qemu-img create -u` does not open the backing image, so the overlay needs
    the size spelled out (#7675). The backing is always passed as `-F qcow2`.
    """
    with image.open("rb") as handle:
        header = handle.read(32)
    if len(header) < 32 or header[:4] != b"QFI\xfb":
        raise ValueError(f"KVM backing image is not a qcow2 image: {image}")
    return int.from_bytes(header[24:32], "big")


def kvm_prepare_overlay(recovery_dir: Path, scratch_mount: Path, *,
                        image: str = DEFAULT_KVM_IMAGE, run_id: str | None = None) -> tuple[Path, Path]:
    """Create an ephemeral CoW qcow2 overlay under FORGE_KVM_SCRATCH_MOUNT."""
    if not recovery_dir.is_dir():
        raise FileNotFoundError(f"FORGE_MACOS_RECOVERY_DIR does not exist: {recovery_dir}")
    if not scratch_mount.is_dir():
        raise FileNotFoundError(f"FORGE_KVM_SCRATCH_MOUNT does not exist: {scratch_mount}")
    scratch_dir = scratch_mount / f"obs-kvm-{run_id or uuid.uuid4().hex[:12]}"
    scratch_dir.mkdir(parents=True, exist_ok=False)
    scratch_dir.chmod(0o777)
    overlay = scratch_dir / "overlay.qcow2"
    backing = kvm_backing_image(recovery_dir)
    container_backing = f"/opt/macos-recovery/{backing.name}" if backing else None
    backing_size = str(qcow2_virtual_size(backing)) if backing else None
    if shutil.which("qemu-img"):
        cmd = (["qemu-img", "create", "-f", "qcow2", "-u", "-b", container_backing, "-F", "qcow2", str(overlay),
                backing_size]
               if container_backing else ["qemu-img", "create", "-f", "qcow2", str(overlay), "64G"])
    else:
        mounts = ["-v", f"{scratch_dir}:/scratch"]
        if container_backing:
            mounts.extend(["-v", f"{recovery_dir}:/opt/macos-recovery:ro"])
            tail = ["create", "-f", "qcow2", "-u", "-b", container_backing, "-F", "qcow2", "/scratch/overlay.qcow2",
                    backing_size]
        else:
            tail = ["create", "-f", "qcow2", "/scratch/overlay.qcow2", "64G"]
        cmd = ["docker", "run", "--rm", *mounts, "--entrypoint", "qemu-img", image, *tail]
    subprocess.run(cmd, check=True)
    if overlay.is_file():
        overlay.chmod(0o666)
    return scratch_dir, overlay


def kvm_docker_run_command(name: str, overlay: Path, recovery_dir: Path, scratch_dir: Path, *,
                           image: str = DEFAULT_KVM_IMAGE, publish_host: str = "127.0.0.1",
                           port: int = DEFAULT_KVM_HOST_PORT, kvm_gid: int | None = None) -> list[str]:
    """Build the ephemeral `docker run -d` command for warm-snapshotted `docker-mac-x64`."""
    cmd = [
        "docker", "run", "-d", "--name", name,
        "--device=/dev/kvm:/dev/kvm",
    ]
    if kvm_gid is not None:
        cmd.extend(["--group-add", str(kvm_gid)])
    cmd.extend([
        "-p", f"{publish_host}:{port}:{DEFAULT_KVM_EXECD_PORT}",
        "-e", "RAM=8", "-e", "CORES=2", "-e", "THREADS=4", "-e", "DISPLAY_MODE=none",
        "-v", f"{overlay}:/home/user/OSX-KVM/mac_hdd_ng.img",
        "-v", f"{recovery_dir}:/opt/macos-recovery:ro",
        "-v", f"{scratch_dir}:/work",
    ])
    launcher = recovery_dir / "Launch-penryn-avx2.sh"
    if launcher.is_file():
        cmd.extend(["-v", f"{launcher}:/home/user/OSX-KVM/Launch.sh:ro"])
    if (recovery_dir / "vm.state.zst").is_file():
        cmd.extend([
            "-p", f"{publish_host}:0:{DEFAULT_KVM_QMP_PORT}",
            "-e", "INCOMING=exec:zstd -dc /opt/macos-recovery/vm.state.zst",
            "-e", f"EXTRA=-qmp tcp:0.0.0.0:{DEFAULT_KVM_QMP_PORT},server,nowait",
        ])
    cmd.append(image)
    return cmd


def _qmp_read_return(stream, deadline: float) -> dict:
    while time.monotonic() < deadline:
        raw = stream.readline()
        if not raw:
            raise EOFError("QMP closed while waiting for return")
        msg = json.loads(raw.decode("utf-8"))
        if "return" in msg:
            return msg["return"]
    raise TimeoutError("QMP timed out waiting for return")


def _qmp_resume_session(host: str, port: int, deadline: float) -> bool:
    with socket.create_connection((host, port), timeout=2.0) as sock:
        sock.settimeout(2.0)
        stream = sock.makefile("rwb", buffering=0)
        if not stream.readline():
            return False
        stream.write(b'{"execute":"qmp_capabilities"}\n')
        _qmp_read_return(stream, deadline)
        while time.monotonic() < deadline:
            stream.write(b'{"execute":"query-status"}\n')
            status = _qmp_read_return(stream, deadline)
            if status.get("running"):
                return True
            if status.get("status") != "inmigrate":
                stream.write(b'{"execute":"cont"}\n')
                _qmp_read_return(stream, deadline)
            time.sleep(0.5)
    return False


def kvm_resume_snapshot_qmp(host: str, port: int, *, timeout_s: float = 90.0) -> None:
    """Wait for QEMU incoming snapshot migration via QMP TCP and issue `cont` until running."""
    deadline = time.monotonic() + timeout_s
    while time.monotonic() < deadline:
        try:
            if _qmp_resume_session(host, port, deadline):
                return
        except (OSError, EOFError, ValueError):
            pass
        time.sleep(0.25)
    raise TimeoutError(f"QEMU QMP at {host}:{port} did not reach running state within {timeout_s}s")


def kvm_pack_fallout_payload(root: Path, work: Path, tests: list[dict]) -> bytes:
    """Pack ONLY the Tier 2 fallout test binaries, libobs variants, and dylib dependencies."""
    libs, qt = dependency_roots(root)
    paths: set[Path] = set()
    for test in tests:
        binary = Path(test["command"][0])
        if binary.is_file():
            paths.add(binary)
    for tree in (work / "libobs", work / "libobs-c-reference", libs, qt, qt.parent / "plugins"):
        if tree.is_dir():
            paths.update(p for p in tree.rglob("*") if p.is_file() or p.is_symlink())
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
        for path in sorted(paths):
            archive.add(path, arcname=path.relative_to(root).as_posix(), recursive=False)
    return buffer.getvalue()


def _kvm_guest_command(root: Path, test: dict, guest_root: str) -> tuple[str, str]:
    props = {prop["name"]: prop["value"] for prop in test.get("properties", [])}
    rewritten = [arg.replace(str(root), guest_root) for arg in test["command"]]
    cwd = (props.get("WORKING_DIRECTORY") or str(Path(test["command"][0]).parent)).replace(str(root), guest_root)
    return shlex.join(rewritten), cwd


def _kvm_execute_fallout(client: MacExecdClient, root: Path, work: Path,
                         tests: list[dict], expected_names: set[str]) -> None:
    planned_names = {test["name"] for test in tests}
    if planned_names != expected_names:
        raise ValueError(f"KVM fallout plan mismatch: missing={sorted(expected_names - planned_names)}, "
                         f"extra={sorted(planned_names - expected_names)}")
    guest_root = "/tmp/obs-kvm-bundle"
    payload = kvm_pack_fallout_payload(root, work, tests)
    client.upload("obs-kvm-payload.tar.gz", payload)
    unpack = client.exec(f"rm -rf {guest_root} && mkdir -p {guest_root} && tar -xzf /tmp/obs-kvm-payload.tar.gz -C {guest_root}")
    if unpack["exit_code"] != 0:
        raise RuntimeError(f"failed to unpack KVM fallout payload: {unpack['stderr'] or unpack['stdout']}")
    libs, qt = dependency_roots(root)
    rel_libs = libs.relative_to(root).as_posix()
    rel_qt = qt.relative_to(root).as_posix()
    rel_plugins = (qt.parent / "plugins").relative_to(root).as_posix()
    for variant in ("OFF", "ON"):
        rel_core = (work / ("libobs-c-reference" if variant == "OFF" else "libobs")).relative_to(root).as_posix()
        base_env = {
            "DYLD_LIBRARY_PATH": f"{guest_root}/{rel_libs}",
            "DYLD_FRAMEWORK_PATH": f"{guest_root}/{rel_core}:{guest_root}/{rel_qt}",
            "QT_QPA_PLATFORM": "offscreen",
            "QT_PLUGIN_PATH": f"{guest_root}/{rel_plugins}",
        }
        print(f"== [{variant}] kvm fallout ({len(tests)} tests)", flush=True)
        for test in tests:
            cmd, cwd = _kvm_guest_command(root, test, guest_root)
            env = {k: v.replace(str(root), guest_root) for k, v in _ctest_test_env(test, base_env).items()}
            result = client.exec(cmd, env=env, cwd=cwd)
            if result["exit_code"] != 0:
                print(f"FAIL [{variant}] {test['name']} (rc={result['exit_code']}):\n"
                      f"{result['stdout']}\n{result['stderr']}", flush=True)
                sys.exit(result["exit_code"] or 1)


def run_kvm_suites(root: Path, work_name: str, *, tiers_path: Path = TIERS_MANIFEST,
                   execd_url: str | None = None, image: str | None = None,
                   recovery_dir: Path | None = None, scratch_mount: Path | None = None) -> None:
    """Run ONLY the Tier 2 fallout list inside an ephemeral x86_64 Darwin KVM guest."""
    work = root / work_name
    tiers = load_execution_tiers(tiers_path)
    expected_names = {entry["name"] for entry in tiers.get("tier2_kvm", {}).get("ctest", [])}
    include_re = kvm_include_regex(tiers)
    tests = ctest_plan(work, include_regex=include_re)
    url = execd_url or os.environ.get("OBS_KVM_EXECD_URL")
    if url:
        client = MacExecdClient(url)
        client.wait_ready()
        _kvm_execute_fallout(client, root, work, tests, expected_names)
        return
    rec_dir = recovery_dir or Path(os.environ.get("FORGE_MACOS_RECOVERY_DIR", ""))
    scr_dir = scratch_mount or Path(os.environ.get("FORGE_KVM_SCRATCH_MOUNT", ""))
    kvm_image = image or os.environ.get("OBS_KVM_IMAGE") or tiers.get("tier2_kvm", {}).get("image", DEFAULT_KVM_IMAGE)
    publish_host = os.environ.get("FORGE_DOCKER_PUBLISH_HOST", "127.0.0.1")
    run_id = uuid.uuid4().hex[:12]
    container = f"obs-macos-kvm-{run_id}"
    scratch_dir, overlay = kvm_prepare_overlay(rec_dir, scr_dir, image=kvm_image, run_id=run_id)
    explicit_port = os.environ.get("OBS_KVM_HOST_PORT")
    requested_port = int(explicit_port) if explicit_port else 0
    kvm_gid = Path("/dev/kvm").stat().st_gid if Path("/dev/kvm").exists() else None
    try:
        subprocess.run(
            kvm_docker_run_command(container, overlay, rec_dir, scratch_dir,
                                   image=kvm_image, publish_host=publish_host,
                                   port=requested_port, kvm_gid=kvm_gid),
            check=True,
        )
        if requested_port == 0:
            port_out = subprocess.run(
                ["docker", "port", container, f"{DEFAULT_KVM_EXECD_PORT}/tcp"],
                capture_output=True, text=True, check=True,
            ).stdout.strip().splitlines()[0]
            host_port = int(port_out.rsplit(":", 1)[1])
        else:
            host_port = requested_port
        if (rec_dir / "vm.state.zst").is_file():
            qmp_out = subprocess.run(
                ["docker", "port", container, f"{DEFAULT_KVM_QMP_PORT}/tcp"],
                capture_output=True, text=True, check=True,
            ).stdout.strip().splitlines()[0]
            qmp_port = int(qmp_out.rsplit(":", 1)[1])
            kvm_resume_snapshot_qmp(publish_host, qmp_port)
        client = MacExecdClient(f"http://{publish_host}:{host_port}")
        client.wait_ready()
        _kvm_execute_fallout(client, root, work, tests, expected_names)
    finally:
        subprocess.run(["docker", "rm", "-f", container], check=False, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        shutil.rmtree(scratch_dir, ignore_errors=True)


def run_core_suite(root: Path, work_name: str, core: Path, variant: str, *, jobs: int) -> None:
    """Run the prebuilt registry against a natively built Cargo core.

    The tests ask for @rpath/obs.dylib; dyld resolves it by leaf name through
    DYLD_LIBRARY_PATH, so the Cargo-built core is presented under that name and
    a loader probe proves it (and not a bundled libobs) was the image loaded.
    """
    work = root / work_name
    directory = work / f"core-{variant}"
    framework = directory / "libobs.framework/Versions/A"
    framework.mkdir(parents=True, exist_ok=True)
    link = framework / "libobs"
    link.unlink(missing_ok=True)
    link.symlink_to(core.resolve())
    env = suite_environment(root, work, "ON", core_directory=directory)
    print(f"== Cargo [{variant}] ctest", flush=True)
    result = subprocess.run(ctest_command(work, jobs), env=env)
    if result.returncode:
        sys.exit(result.returncode)
    probe_env = dict(env, DYLD_PRINT_LIBRARIES="1")
    log = directory / "loader.log"
    with log.open("wb+") as stream:
        result = subprocess.run([str(work / "test/cmocka/test_bitstream")], env=probe_env, stdout=stream,
                                stderr=subprocess.STDOUT)
    if result.returncode:
        sys.exit(result.returncode)
    # dyld reports the resolved image path, i.e. the Cargo-built core behind the symlink.
    loaded = log.read_text(errors="replace")
    if str(directory) not in loaded and str(core.resolve()) not in loaded:
        raise ValueError(f"Cargo [{variant}] tests did not load {link}; see {log}")


def probe(root: Path, work_name: str, test: str, *, seconds: int) -> int:
    """Run one test directly with verbose ASan, sampling the process if it hangs (diagnostic)."""
    work = root / work_name
    env = suite_environment(root, work, "ON")
    env["ASAN_OPTIONS"] = "verbosity=1:symbolize=0:detect_leaks=0"
    executable = next(work.rglob(test))
    process = subprocess.Popen([str(executable)], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        output, _ = process.communicate(timeout=seconds)
        print(output[-4000:])
        print(f"probe {test}: exit {process.returncode}")
        return process.returncode
    except subprocess.TimeoutExpired:
        print(f"probe {test}: hung after {seconds}s; sampling", flush=True)
        subprocess.run(["sample", str(process.pid), "2", "-file", "/dev/stdout"], check=False, timeout=60)
        process.kill()
        output, _ = process.communicate()
        print((output or "")[-4000:])
        return 124


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    command = sub.add_parser("stage")
    command.add_argument("--root", type=Path, default=ROOT)
    command.add_argument("--work", type=Path, required=True)
    command.add_argument("--output", type=Path, required=True)
    command.add_argument("--source-sha", required=True)
    command.add_argument("--arch", choices=SUPPORTED_ARCHES, default="arm64")
    command = sub.add_parser("ctest-core")
    command.add_argument("--root", type=Path, default=ROOT)
    command.add_argument("--work-name", default="build_cmocka_link_mac-arm64")
    command.add_argument("--core", type=Path, required=True)
    command.add_argument("--variant", required=True)
    command.add_argument("--jobs", type=int, default=3)
    command.add_argument("--arch", choices=SUPPORTED_ARCHES, default="arm64")
    command = sub.add_parser("probe")
    command.add_argument("--root", type=Path, default=ROOT)
    command.add_argument("--work-name", default="build_cmocka_link_mac-arm64")
    command.add_argument("--test", required=True)
    command.add_argument("--seconds", type=int, default=60)
    command.add_argument("--arch", choices=SUPPORTED_ARCHES, default="arm64")
    command = sub.add_parser("run")
    command.add_argument("--root", type=Path, default=ROOT)
    command.add_argument("--source-sha", required=True)
    command.add_argument("--jobs", type=int, default=None)
    command.add_argument("--arch", choices=SUPPORTED_ARCHES, default="arm64")
    mode = command.add_mutually_exclusive_group()
    mode.add_argument("--darling", action="store_true")
    mode.add_argument("--kvm", action="store_true")
    mode.add_argument("--tier2-kvm-only", action="store_true")
    command.add_argument("--tiers", type=Path, default=TIERS_MANIFEST)
    command.add_argument("--shim", type=Path, default=None)
    command.add_argument("--darling-prefix", type=Path, default=None)
    command.add_argument("--kvm-image", default=None)
    command.add_argument("--kvm-execd-url", default=None)
    command.add_argument("--kvm-recovery-dir", type=Path, default=None)
    command.add_argument("--kvm-scratch", type=Path, default=None)
    return parser


def main() -> int:
    args = build_parser().parse_args()
    if args.action == "stage":
        manifest = stage(args.root, args.work.resolve(), args.output, source_sha=args.source_sha, arch=args.arch)
        print(f"staged {len(manifest['files'])} files, {manifest['tests']} tests ({args.arch})")
        return 0
    if args.action == "probe":
        return probe(args.root, args.work_name, args.test, seconds=args.seconds)
    if args.action == "ctest-core":
        run_core_suite(args.root, args.work_name, args.core, args.variant, jobs=args.jobs)
        return 0
    # unpack already extracted the bundle over the common checkout; verify in place.
    expected_arch = "x86_64" if (args.darling or args.kvm) else args.arch
    macos_test_artifact.refuse_rosetta(expected_arch)
    manifest = verify_in_place(args.root, args.source_sha, expected_arch=expected_arch)
    if args.darling:
        run_darling_suites(args.root, manifest["work"], jobs=args.jobs or DEFAULT_DARLING_JOBS,
                           tiers_path=args.tiers, shim_path=args.shim, darling_prefix=args.darling_prefix)
        return 0
    if args.kvm:
        run_kvm_suites(args.root, manifest["work"], tiers_path=args.tiers, execd_url=args.kvm_execd_url,
                       image=args.kvm_image, recovery_dir=args.kvm_recovery_dir, scratch_mount=args.kvm_scratch)
        return 0
    if args.tier2_kvm_only:
        run_suites(args.root, manifest["work"], jobs=args.jobs or 3,
                   include_regex=kvm_include_regex(tiers_path=args.tiers))
        return 0
    run_suites(args.root, manifest["work"], jobs=args.jobs or 3)
    return 0


def verify_in_place(root: Path, source_sha: str, *, expected_arch: str | None = None) -> dict:
    manifest = json.loads((root / "manifest.json").read_text())
    if manifest.get("source_sha") != source_sha:
        raise ValueError(f"bundle source {manifest.get('source_sha')} is not {source_sha}")
    actual_arch = manifest.get("arch", "arm64")
    if expected_arch is not None and actual_arch != expected_arch:
        raise ValueError(f"bundle arch {actual_arch} does not match expected {expected_arch}")
    for relative in manifest.get("directories", []):
        if not (root / relative).is_dir():
            raise ValueError(f"missing bundle directory: {relative}")
    for relative, digest in manifest["files"].items():
        path = root / relative
        if not path.is_file():
            raise ValueError(f"missing bundle file: {relative}")
        if sha256(path) != digest:
            raise ValueError(f"hash mismatch: {relative}")
    return manifest


if __name__ == "__main__":
    raise SystemExit(main())
